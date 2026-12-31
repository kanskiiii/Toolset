//! Finds the PC's lights and keeps them doing what the user chose.
//!
//! Three ways to reach them: the lighting controller on the board (Gigabyte, MSI, Asus, ASRock and a few more), Windows Dynamic Lighting, and OpenRGB
//! if the user runs it or lets the app start it. Keyboards, mice and other things on the desk are left alone.
use crate::asrock_lights::{Asrock, Zone};
use crate::asus_lights::Asus;
use crate::bluetooth_lights::{Air, Strip};
use crate::board_lights::{self, Board, Port, STRIP, built_in};
use crate::controller::Controller;
pub use crate::effects::rgb;
use crate::effects::{Effect, Light, Pc, Rgb, render};
use crate::maker_lights::Maker;
use crate::msi_lights::Msi;
use crate::msi_more_lights::{New, Old};
use crate::openrgb::{self, Helper, OpenRgb};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Lights::{LampArray, LampArrayKind};
use windows::UI::Color;

pub const FPS: f64 = 25.0;
/// Percent of brightness per second. All the fans going from dark to full at once is a jump in power that a PC may not survive.
// shortcut: flashing effects and brighter colours still jump, limit the colours themselves if that ever causes trouble.
const RISE: f64 = 40.0;

fn rise(level: f64, target: f64, secs: f64) -> f64 {
    target.min(level + RISE * secs)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lights {
    /// The app leaves the lights alone until the user turns this on.
    pub on: bool,
    /// Everything does what `light` says.
    pub together: bool,
    /// The first version kept three places instead. The first of them is what the user saw.
    #[serde(alias = "places", deserialize_with = "one_or_old")]
    pub light: Light,
    /// By the id of the device. One that isn't here follows `light`.
    pub own: BTreeMap<String, Light>,
    /// Tell an ASRock board that its 3-pin outputs are as long as they can be. Some boards think nothing is plugged in.
    pub full_strips: bool,
    /// The app starts OpenRGB without a window, for lights only OpenRGB can reach.
    pub openrgb: bool,
    /// Boxes and strips the user picked from what was found over Bluetooth.
    pub bluetooth: Vec<Strip>,
}

fn one_or_old<'de, D: Deserializer<'de>>(d: D) -> Result<Light, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Old([Light; 3]),
        One(Light),
    }
    Ok(match Kept::deserialize(d)? {
        Kept::Old([l, ..]) | Kept::One(l) => l,
    })
}

impl Default for Lights {
    fn default() -> Self {
        Self { on: false, together: true, light: Light::default(), own: BTreeMap::new(), full_strips: false, openrgb: false, bluetooth: vec![] }
    }
}

impl Lights {
    pub fn validate(&self) -> Result<(), String> {
        if self.own.len() > 100 || self.own.keys().any(|k| k.len() > 500) {
            return Err("Too many lights".into());
        }
        if self.bluetooth.len() > 12 {
            return Err("Up to 12 Bluetooth lights work at once".into());
        }
        self.bluetooth.iter().try_for_each(Strip::validate)?;
        std::iter::once(&self.light).chain(self.own.values()).try_for_each(Light::validate)
    }

    fn own(&self, device: &str) -> Option<&Light> {
        self.own.get(device).filter(|_| !self.together)
    }
}

/// Seconds that the page's preview counts too, so both show the same moment.
pub fn clock() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64() % 86400.0
}

#[derive(Clone, Serialize)]
pub struct Found {
    id: String,
    name: String,
    about: String,
    /// How many can have their own colour.
    lights: usize,
    /// "board", "windows", "openrgb" or "bluetooth"
    through: &'static str,
    /// One colour for all of it, so it stays calm while a pattern moves around the fans.
    calm: bool,
    /// Windows gives its lights to one app at a time, usually the one in front. One on Bluetooth may be away.
    ready: bool,
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    /// False until the first search is over.
    looked: bool,
    devices: Vec<Found>,
    board: Option<String>,
    openrgb: bool,
    /// OpenRGB was started and is still looking for its lights.
    waiting: bool,
    problem: Option<String>,
    /// Makers with lighting parts in this PC that only OpenRGB can reach.
    others: Vec<&'static str>,
    /// An ASRock board, where the length of the 3-pin outputs can be set.
    asrock: bool,
    /// For someone who helps. No serial numbers.
    details: String,
}

enum Way {
    /// Which of the controllers.
    Board(usize, Port),
    Asrock(Zone),
    /// Which controller, and which of its places.
    Usb(usize, usize),
    Windows(LampArray),
    OpenRgb(usize),
    Air(Air),
}

impl Way {
    /// Whether the light goes on without the app.
    fn alone(&self, l: &Light) -> bool {
        match self {
            Way::Board(..) => built_in(l),
            Way::Asrock(zone) => zone.built_in(l),
            // These keep the last colours they were sent.
            Way::Usb(..) | Way::Air(_) => l.more.is_empty() && matches!(l.effect, Effect::Off | Effect::Steady),
            _ => false,
        }
    }

    fn calm(&self, lights: usize) -> bool {
        match self {
            Way::Board(_, port) => matches!(port, Port::Whole(_)),
            Way::Asrock(zone) => !zone.has_single_lights(),
            _ => lights == 1,
        }
    }
}

/// A pattern that goes around the fans would only make a single light flash.
fn calmed(l: &Light) -> Light {
    let effect = match l.effect {
        Effect::Rainbow => Effect::Cycle,
        Effect::Spin | Effect::Flow | Effect::Waves | Effect::Comet | Effect::Chase | Effect::Wipe | Effect::Twinkle | Effect::Fire => Effect::Steady,
        _ => return l.clone(),
    };
    Light { effect, more: vec![], ..l.clone() }
}

/// White and easy to spot, but not bright.
fn test_light() -> Light {
    Light { effect: Effect::Flashing, color: "#ffffff".into(), brightness: 40, speed: 10, ..Default::default() }
}

#[derive(PartialEq)]
enum Shown {
    /// The controller runs this by itself.
    Own(Light),
    Colors(Vec<Rgb>),
}

impl Shown {
    fn colors(&self, lights: usize, pc: Pc) -> Vec<Rgb> {
        match self {
            Shown::Own(l) => render(l, lights, 0.0, pc),
            Shown::Colors(c) => c.clone(),
        }
    }
}

struct Device {
    found: Found,
    way: Way,
    shown: Option<Shown>,
    /// The brightness it has reached on its way up.
    level: f64,
}

impl Device {
    /// What it should do in the end.
    fn wish(&self, want: &Lights, test: Option<&str>) -> Light {
        match want.own(&self.found.id) {
            _ if test == Some(&self.found.id) => test_light(),
            Some(own) => own.clone(),
            None if self.found.calm => calmed(&want.light),
            None => want.light.clone(),
        }
    }
}

/// Everything that can light up. Lives on the engine's thread.
#[derive(Default)]
struct Rig {
    boards: Vec<Board>,
    asrock: Option<Asrock>,
    /// Controllers that only take colours, by what the page calls them.
    usb: Vec<(&'static str, Box<dyn Controller>)>,
    /// What the MSI controller said about itself, for someone who helps.
    msi_says: String,
    openrgb: Option<OpenRgb>,
    /// The app is about to leave, so nothing may be left in the middle of a movement.
    last: bool,
    devices: Vec<Device>,
    shown_at: Option<Instant>,
    /// Some light is still on its way to its brightness.
    rising: bool,
}

impl Rig {
    /// Adds what is missing and leaves what already works alone.
    fn look(&mut self, model: Option<&str>, bluetooth: &[Strip]) {
        if self.boards.is_empty() {
            self.boards = Board::open_all();
            let all: Vec<_> = self.boards.iter().enumerate().flat_map(|(n, b)| b.places(model).into_iter().map(move |p| (n, p))).collect();
            for (i, (n, (name, about, port))) in all.into_iter().enumerate() {
                let lights = if matches!(port, Port::Strip(_)) { STRIP } else { 1 };
                self.add(format!("board:{i}"), &name, &about, lights, "board", Way::Board(n, port));
            }
        }
        if self.asrock.is_none()
            && let Some(board) = Asrock::open()
        {
            for &zone in &board.zones {
                let (name, about) = zone.name();
                self.add(zone.id(), name, about, 1, "board", Way::Asrock(zone));
            }
            self.asrock = Some(board);
        }
        if self.usb.is_empty() {
            let (msi, says) = Msi::open();
            self.msi_says = says;
            let msi = msi.map(|c| Box::new(c) as Box<dyn Controller>);
            let msi = msi.or_else(|| Some(Box::new(Old::open(model)?))).or_else(|| Some(Box::new(New::open(model)?)));
            self.take("MSI Mystic Light", msi);
            self.take("Asus Aura", Asus::open().map(|c| Box::new(c) as _));
            self.take("USB lighting controller", Maker::open().map(|c| Box::new(c) as _));
        }
        for (id, name, array) in windows_lights().unwrap_or_default() {
            let id = format!("windows:{id}");
            if self.devices.iter().all(|d| d.found.id != id) {
                let lights = array.LampCount().unwrap_or(0).clamp(0, 2000) as usize;
                self.add(id, &name, "Through Windows Dynamic Lighting", lights, "windows", Way::Windows(array));
            }
        }
        for strip in bluetooth {
            let id = format!("bluetooth:{}", strip.address);
            if self.devices.iter().all(|d| d.found.id != id)
                && let Some(air) = Air::new(strip)
            {
                self.add(id, &strip.name, "Over Bluetooth", 1, "bluetooth", Way::Air(air));
            }
        }
        self.look_openrgb();
    }

    fn take(&mut self, name: &'static str, controller: Option<Box<dyn Controller>>) {
        if let Some(c) = controller {
            for (i, p) in c.places().iter().enumerate() {
                self.add(format!("usb:{name}:{}", p.name), &p.name, &p.about, p.lights, "board", Way::Usb(self.usb.len(), i));
            }
            self.usb.push((name, c));
        }
    }

    /// Whether the board itself needs no other program.
    fn has_board(&self) -> bool {
        !self.boards.is_empty() || self.asrock.is_some() || !self.usb.is_empty()
    }

    fn look_openrgb(&mut self) {
        if self.openrgb.is_none()
            && let Ok(mut line) = OpenRgb::connect(([127, 0, 0, 1], openrgb::PORT).into())
        {
            for i in 0..line.devices.len() {
                let d = &line.devices[i];
                // Two programs on one controller would fight over it.
                if d.leds == 0 || d.on_the_desk() || (d.is_board() && self.has_board()) {
                    continue;
                }
                let (name, lights) = (d.name.clone(), d.leds);
                // Two equal memory modules need two ids.
                let same = line.devices[..i].iter().filter(|o| o.name == name).count();
                let id = if same == 0 { format!("openrgb:{name}") } else { format!("openrgb:{name}#{}", same + 1) };
                if line.take_over(i).is_ok() {
                    self.add(id, &name, "Through OpenRGB", lights, "openrgb", Way::OpenRgb(i));
                }
            }
            self.openrgb = Some(line);
        }
    }

    fn add(&mut self, id: String, name: &str, about: &str, lights: usize, through: &'static str, way: Way) {
        if lights > 0 {
            let found = Found { id, name: name.into(), about: about.into(), lights, through, calm: way.calm(lights), ready: true };
            self.devices.push(Device { found, way, shown: None, level: 0.0 });
        }
    }

    /// Another program may have changed the lights, so everything is sent again.
    fn send_again(&mut self) {
        self.boards.iter_mut().for_each(Board::doubt);
        self.devices.iter_mut().for_each(|d| d.shown = None);
    }

    fn drop_openrgb(&mut self) {
        self.openrgb = None;
        self.devices.retain(|d| !matches!(d.way, Way::OpenRgb(_)));
    }

    /// Sends only what changed since the last time.
    fn show(&mut self, want: &Lights, test: Option<&str>, secs: f64, pc: Pc) -> Result<(), String> {
        if let Some(board) = self.asrock.as_mut() {
            board.stretch(want.full_strips)?;
        }
        // After a rest it goes on from where it was instead of catching up.
        let step = self.shown_at.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64().min(0.12));
        self.rising = false;
        for d in &mut self.devices {
            let mut light = d.wish(want, test);
            if let Way::Windows(array) = &d.way {
                d.found.ready = array.IsAvailable().unwrap_or(false);
                if !d.found.ready {
                    d.shown = None;
                    continue;
                }
            }
            if let Way::Air(air) = &d.way {
                d.found.ready = air.ready();
            }
            if self.last && light.moves() && !d.way.alone(&light) {
                light.effect = Effect::Steady;
            }
            let target = if light.effect == Effect::Off { 0.0 } else { f64::from(light.brightness) };
            d.level = rise(d.level, target, step);
            self.rising |= d.level < target;
            light.brightness = d.level.round() as u8;
            let light = &light;
            let next = match d.way {
                _ if d.way.alone(light) => Shown::Own(light.clone()),
                _ => Shown::Colors(render(light, d.found.lights, secs, pc)),
            };
            if d.shown.as_ref() == Some(&next) {
                continue;
            }
            match (&d.way, &next) {
                (Way::Board(n, port), next) => {
                    let board = self.boards.get_mut(*n).ok_or("The lighting controller on the motherboard is gone")?;
                    match next {
                        Shown::Own(l) => board.run(*port, l)?,
                        Shown::Colors(c) => board.show(*port, c)?,
                    }
                }
                (Way::Asrock(zone), next) => {
                    let board = self.asrock.as_mut().ok_or("The ASRock lighting controller is gone")?;
                    match next {
                        Shown::Own(l) => board.run(*zone, l)?,
                        Shown::Colors(c) => board.show(*zone, c)?,
                    }
                }
                (Way::Usb(n, place), next) => {
                    self.usb.get_mut(*n).ok_or("The lighting controller on the motherboard is gone")?.1.show(*place, &next.colors(d.found.lights, pc))?;
                }
                (Way::Air(air), next) => air.show(next.colors(1, pc).first().copied().unwrap_or_default()),
                (Way::Windows(array), Shown::Colors(c)) => {
                    let colors: Vec<Color> = c.iter().map(|&[r, g, b]| Color { A: 255, R: r, G: g, B: b }).collect();
                    let all: Vec<i32> = (0..colors.len() as i32).collect();
                    array.SetColorsForIndices(&colors, &all).map_err(|e| format!("Windows refused to light {}: {}", d.found.name, e.message()))?;
                }
                (Way::OpenRgb(i), Shown::Colors(c)) => {
                    self.openrgb.as_mut().ok_or("OpenRGB is gone")?.show(*i, c).map_err(|_| "OpenRGB stopped answering")?;
                }
                _ => {}
            }
            d.shown = Some(next);
        }
        self.boards.iter_mut().try_for_each(Board::finish)?;
        self.usb.iter_mut().try_for_each(|c| c.1.finish())
    }

    /// Leaves something that needs no app, so no light freezes in the middle of an effect.
    fn settle(&mut self, want: &Lights) {
        self.last = true;
        let mut calm = want.clone();
        calm.light = resting(&want.light);
        calm.own.values_mut().for_each(|l| *l = resting(l));
        let _ = self.show(&calm, None, 0.0, Pc::default());
        self.last = false;
    }
}

/// The nearest thing a controller can do alone, or a colour that stays.
fn resting(l: &Light) -> Light {
    let effect = match l.effect {
        _ if built_in(l) || !l.moves() => return l.clone(),
        Effect::Breathing | Effect::Flashing | Effect::DoubleFlash => l.effect,
        Effect::Cycle | Effect::Random | Effect::Rainbow => Effect::Cycle,
        _ => Effect::Steady,
    };
    Light { effect, more: vec![], ..l.clone() }
}

fn windows_lights() -> windows::core::Result<Vec<(String, String, LampArray)>> {
    // Keyboards, mice, headsets and the like stay as they are.
    let ours = [LampArrayKind::Undefined, LampArrayKind::Scene, LampArrayKind::Chassis];
    let mut found = vec![];
    for info in DeviceInformation::FindAllAsyncAqsFilter(&LampArray::GetDeviceSelector()?)?.join()? {
        let id = info.Id()?;
        // One that is broken doesn't hide the others.
        if let Ok(array) = LampArray::FromIdAsync(&id).and_then(|a| a.join())
            && ours.contains(&array.LampArrayKind()?)
        {
            found.push((String::from_utf16_lossy(&id), String::from_utf16_lossy(&info.Name()?), array));
        }
    }
    Ok(found)
}

#[derive(Default)]
struct Orders {
    want: Lights,
    pc: Pc,
    look: bool,
    /// Which light is being tried out, and until when.
    test: Option<(String, Instant)>,
    restart: bool,
    quit: bool,
    news: bool,
    /// Some light would stop moving without the app.
    busy: bool,
    status: Status,
}

#[derive(Clone, Default)]
pub struct Engine(Arc<(Mutex<Orders>, Condvar)>);

impl Engine {
    fn orders(&self) -> MutexGuard<'_, Orders> {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(&self, change: impl FnOnce(&mut Orders)) {
        let mut o = self.orders();
        change(&mut o);
        o.news = true;
        self.0.1.notify_all();
    }

    pub fn want(&self, lights: Lights) {
        self.tell(|o| o.want = lights);
    }

    /// Doesn't wake the engine. The effects that follow the PC look by themselves.
    pub fn feed(&self, pc: Pc) {
        self.orders().pc = pc;
    }

    /// Controllers forget the app's lights when they lose power, as in sleep.
    pub fn restart(&self) {
        self.tell(|o| o.restart = true);
    }

    pub fn look(&self) {
        self.tell(|o| o.look = true);
    }

    /// Blinks one light for a few seconds, so the user sees which one it is and whether it listens.
    pub fn test(&self, device: String) {
        self.tell(|o| o.test = Some((device, Instant::now() + Duration::from_secs(6))));
    }

    pub fn status(&self) -> Status {
        self.orders().status.clone()
    }

    pub fn needs_app(&self) -> bool {
        self.orders().busy
    }

    pub fn pc(&self) -> Pc {
        self.orders().pc
    }

    /// Waits a moment, so the lights are left in a good state when the app closes.
    pub fn stop(&self) {
        self.tell(|o| o.quit = true);
        let _ = self.0.1.wait_timeout_while(self.orders(), Duration::from_secs(1), |o| o.quit);
    }

    pub fn start(&self, model: impl FnOnce() -> Option<String> + Send + 'static) {
        let me = self.clone();
        thread::spawn(move || {
            me.run(model());
            me.orders().quit = false;
            me.0.1.notify_all();
        });
    }

    fn run(&self, model: Option<String>) {
        let mut rig = Rig::default();
        let (mut looked, mut lit) = (false, false);
        let mut retry: Option<Instant> = None;
        let mut others = vec![];
        let mut strips: Vec<Strip> = vec![];
        let mut asked = Lights::default();
        let mut claimed = Instant::now();
        let maker = model.as_deref().and_then(board_maker);
        let mut parts = String::new();
        let mut helper = Helper::default();
        // Until when OpenRGB may take to answer after it was started. It is started once for every time it's switched on.
        let (mut helped, mut patience) = (false, None::<Instant>);
        let mut heard = Instant::now();
        let mut next = Instant::now();
        loop {
            let (want, pc, test, look, restart, quit) = {
                let mut o = self.orders();
                o.news = false;
                o.test = o.test.take().filter(|t| t.1 > Instant::now());
                (o.want.clone(), o.pc, o.test.clone().map(|t| t.0), std::mem::take(&mut o.look), std::mem::take(&mut o.restart), o.quit)
            };
            if quit || (lit && !want.on) {
                if lit {
                    rig.settle(&want);
                }
                if quit {
                    helper.stop();
                    return;
                }
            }
            // One that was added or removed.
            let restart = restart || strips != want.bluetooth;
            strips.clone_from(&want.bluetooth);
            let retrying = retry.is_some_and(|at| at <= Instant::now());
            if restart || retrying {
                rig = Rig::default();
                retry = None;
            }
            if look || ((want.on || looked) && (!looked || restart || retrying)) {
                rig.look(model.as_deref(), &strips);
                (others, parts) = usb_parts(&board_lights::interfaces());
                looked = true;
            }
            let help = want.on && want.openrgb;
            if help != helped || (help && restart) {
                helped = help;
                patience = None;
                if !help {
                    helper.stop();
                    rig.drop_openrgb();
                } else if rig.openrgb.is_none() && helper.start() {
                    patience = Some(Instant::now() + Duration::from_secs(60));
                }
            }
            if heard.elapsed() > Duration::from_secs(1) {
                heard = Instant::now();
                if patience.is_some() {
                    rig.look_openrgb();
                    patience = patience.filter(|&until| rig.openrgb.is_none() && until > Instant::now());
                }
                if rig.openrgb.as_ref().is_some_and(OpenRgb::changed) {
                    rig.drop_openrgb();
                    rig.look(model.as_deref(), &strips);
                }
            }

            // What the user picks always takes, whatever happened to the controller before.
            let picked = asked != want;
            if picked {
                asked.clone_from(&want);
                rig.send_again();
            }
            // Not for every step of a slider, because some lights flash at it.
            if want.on && (picked || test.is_some()) && claimed.elapsed() > Duration::from_secs(5) {
                claimed = Instant::now();
                rig.usb.iter_mut().for_each(|c| c.1.claim());
                rig.send_again();
            }
            let mut problem = None;
            if want.on && retry.is_none() {
                problem = rig.show(&want, test.as_deref(), clock(), pc).err();
                if problem.is_some() {
                    retry = Some(Instant::now() + Duration::from_secs(3));
                }
            }
            lit = want.on;
            let used = || rig.devices.iter().map(|d| (d, d.wish(&want, test.as_deref())));
            let busy = want.on && used().any(|(d, l)| l.moves() && !d.way.alone(&l));
            let pace = if !want.on || (rig.devices.is_empty() && patience.is_none() && rig.openrgb.is_none()) {
                None
            } else if retry.is_some() {
                Some(3.0)
            } else if used().any(|(d, l)| d.found.ready && l.moves() && !follows(&l) && !d.way.alone(&l)) {
                Some(1.0 / FPS)
            } else if rig.rising || test.is_some() {
                Some(0.1)
            } else if used().any(|(d, l)| follows(&l) || matches!(d.found.through, "windows" | "bluetooth")) || rig.openrgb.is_some() || patience.is_some() {
                Some(1.0)
            } else {
                None
            };

            let mut o = self.orders();
            o.busy = busy;
            // A problem stays on the page until a try goes well.
            let problem = if retry.is_some() { problem.or(o.status.problem.take()) } else { problem };
            o.status = Status {
                looked,
                devices: rig.devices.iter().map(|d| d.found.clone()).collect(),
                board: rig.boards.first().map(Board::name).or_else(|| Some(if rig.asrock.is_some() { "ASRock Polychrome" } else { rig.usb.first()?.0 }.into())),
                openrgb: rig.openrgb.is_some(),
                waiting: patience.is_some(),
                problem,
                others: needs_openrgb(&others, maker, rig.has_board()),
                asrock: rig.asrock.is_some(),
                details: format!(
                    "Board: {}\nUSB lighting parts: {parts}\n{}{}{}Lights: {}",
                    model.as_deref().unwrap_or("unknown"),
                    rig.asrock.as_ref().map(|a| a.about() + "\n").unwrap_or_default(),
                    rig.msi_says,
                    rig.usb.iter().map(|c| c.1.about()).collect::<String>(),
                    rig.devices.iter().map(|d| format!("{} ({})", d.found.name, d.found.through)).collect::<Vec<_>>().join(", "),
                ),
            };
            match pace {
                Some(secs) => {
                    // Counted from the last plan, because Windows wakes a thread up to 16 ms late.
                    let (now, step) = (Instant::now(), Duration::from_secs_f64(secs));
                    next = retry.map_or((next + step).clamp(now, now + step), |at| at.max(now));
                    drop(self.0.1.wait_timeout_while(o, next - now, |o| !o.news));
                }
                None => drop(self.0.1.wait_while(o, |o| !o.news)),
            }
        }
    }
}

/// Programs that set the lights too, by how the names of their processes begin. Many of them go on without a window.
const RIVALS: [(&str, &str); 16] = [
    ("ledkeeper", "MSI Center"), ("mystic", "MSI Center"), ("msi center", "MSI Center"), ("msi.central", "MSI Center"), ("msi_central", "MSI Center"), ("dragoncenter", "Dragon Center"),
    ("lightingservice", "Armoury Crate"), ("armourycrate", "Armoury Crate"), ("rgbfusion", "RGB Fusion"), ("omen", "OMEN Gaming Hub"), ("icue", "iCUE"), ("signalrgb", "SignalRGB"),
    ("asrrgbled", "Polychrome Sync"), ("asrpolychrome", "Polychrome Sync"), ("legionzone", "Legion Zone"), ("jackrgb", "JackRGB"),
];

/// Those that run now.
pub fn rivals<'a>(processes: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let all: Vec<_> = processes.map(str::to_ascii_lowercase).collect();
    let mut found: Vec<_> = RIVALS.iter().filter(|r| all.iter().any(|p| p.starts_with(r.0))).map(|r| r.1).collect();
    found.dedup();
    found
}

/// Makers whose lighting may need OpenRGB, and every lighting part's numbers. The rest of the name can hold a serial number.
fn usb_parts(names: &[String]) -> (Vec<&'static str>, String) {
    const MAKERS: [(&str, &str); 12] = [
        ("048d", ""), ("26ce", ""), ("103c", ""), ("17ef", ""), ("0b05", "Asus"), ("0db0", "MSI"), ("1462", "MSI"), ("1b1c", "Corsair"), ("1e71", "NZXT"), ("0cf2", "Lian Li"), ("2516", "Cooler Master"), ("264a", "Thermaltake"),
    ];
    let mut parts: Vec<(&str, String)> = names
        .iter()
        .filter_map(|n| {
            let n = n.to_ascii_lowercase();
            let part = n.get(n.find("vid_")?..)?.get(..17)?.to_string();
            MAKERS.iter().find(|(id, _)| part[4..].starts_with(id)).map(|m| (m.1, part))
        })
        .collect();
    parts.sort();
    parts.dedup();
    let mut makers: Vec<_> = parts.iter().map(|p| p.0).filter(|m| !m.is_empty()).collect();
    makers.dedup();
    (makers, if parts.is_empty() { "none".into() } else { parts.into_iter().map(|p| p.1).collect::<Vec<_>>().join(", ") })
}

/// Makers of boards whose lights sit where only a driver reaches them, unless the board has a USB controller.
fn board_maker(model: &str) -> Option<&'static str> {
    let model = model.to_ascii_lowercase();
    let known = [("asus", "Asus"), ("micro-star", "MSI"), ("msi", "MSI"), ("gigabyte", "Gigabyte"), ("asrock", "ASRock"), ("evga", "EVGA"), ("jginyue", "JGINYUE")];
    known.iter().find(|k| model.starts_with(k.0)).map(|k| k.1)
}

/// What the app reaches by itself needs no other program.
fn needs_openrgb(parts: &[&'static str], maker: Option<&'static str>, has_board: bool) -> Vec<&'static str> {
    let own = |m: &str| has_board && Some(m) == maker;
    let mut all: Vec<_> = parts.iter().copied().filter(|m| !own(m)).collect();
    all.extend(maker.filter(|m| !has_board && !parts.contains(m)));
    all
}

fn follows(l: &Light) -> bool {
    matches!(l.effect, Effect::Temperature | Effect::Load)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_versions_choice_is_kept() {
        let old = r##"{"on":true,"together":true,"places":[
            {"effect":"double_flash","color":"#19e36b","brightness":80,"speed":10},
            {"effect":"steady","color":"#7a3cff","brightness":100,"speed":5},
            {"effect":"steady","color":"#7a3cff","brightness":100,"speed":5}]}"##;
        let l: Lights = serde_json::from_str(old).unwrap();
        assert!(l.on && l.together);
        assert_eq!((l.light.effect, l.light.color.as_str(), l.light.brightness), (Effect::DoubleFlash, "#19e36b", 80));
        assert_eq!(serde_json::from_str::<Lights>(&serde_json::to_string(&l).unwrap()).unwrap(), l);
        assert_eq!(serde_json::from_str::<Lights>("{}").unwrap(), Lights::default());
    }

    #[test]
    fn a_device_follows_the_common_light_until_it_has_its_own() {
        let mut l = Lights { together: false, ..Default::default() };
        l.own.insert("board:1".into(), Light { effect: Effect::Fire, ..Default::default() });
        assert_eq!((l.own("board:0"), l.own("board:1").map(|l| l.effect)), (None, Some(Effect::Fire)));
        l.together = true;
        assert_eq!(l.own("board:1"), None);
        l.own.insert("x".into(), Light { speed: 0, ..Default::default() });
        assert!(l.validate().is_err());
    }

    #[test]
    fn what_stays_behind_needs_no_app() {
        for effect in [Effect::Rainbow, Effect::Comet, Effect::Fire, Effect::Load, Effect::Breathing] {
            assert!(built_in(&resting(&Light { effect, more: vec!["#00ff00".into()], ..Default::default() })), "{effect:?}");
        }
        // A mix that stands still can stay as it is.
        let mix = Light { more: vec!["#00ff00".into()], ..Default::default() };
        assert_eq!(resting(&mix), mix);
    }

    #[test]
    fn brightness_rises_gently_and_falls_at_once() {
        let mut level = 5.0;
        let mut steps = 0;
        while level < 100.0 {
            let next = rise(level, 100.0, 0.1);
            assert!(next - level <= 4.001);
            (level, steps) = (next, steps + 1);
        }
        assert!((20..30).contains(&steps), "{steps}");
        assert_eq!((level, rise(level, 20.0, 0.1)), (100.0, 20.0));
    }

    #[test]
    fn a_single_light_stays_calm_unless_it_was_given_the_pattern_itself() {
        let device = |way: Way, lights| {
            let mut rig = Rig::default();
            rig.add("x".into(), "", "", lights, "board", way);
            rig.devices.remove(0)
        };
        let (one, fans) = (device(Way::Board(0, Port::Whole(&[3])), 1), device(Way::Board(0, Port::Strip(0)), STRIP));
        let mut want = Lights { light: Light { effect: Effect::Spin, more: vec!["#00ff00".into()], ..Default::default() }, ..Default::default() };
        assert_eq!((one.wish(&want, None).effect, fans.wish(&want, None).effect), (Effect::Steady, Effect::Spin));
        assert!(built_in(&one.wish(&want, None)));
        want.light.effect = Effect::Breathing;
        assert_eq!(one.wish(&want, None), want.light);
        want.together = false;
        want.own.insert("x".into(), Light { effect: Effect::Fire, ..Default::default() });
        assert_eq!(one.wish(&want, None).effect, Effect::Fire);
        assert_eq!((one.wish(&want, Some("x")), one.wish(&want, Some("y")).effect), (test_light(), Effect::Fire));
    }

    #[test]
    fn other_lighting_programs_are_noticed() {
        assert_eq!(rivals(["LEDKeeper2.exe", "explorer.exe", "Mystic_Light_Service.exe", "iCUE.exe"].into_iter()), ["MSI Center", "iCUE"]);
        assert!(rivals(["Ultimate Toolset.exe", "OpenRGB.exe", "gcc.exe"].into_iter()).is_empty());
    }

    #[test]
    fn only_numbers_of_lighting_parts_are_told() {
        let names = [r"\\?\HID#VID_26CE&PID_01A2#7&SECRET&0", r"\\?\HID#VID_1462&PID_7D25#SERIAL", r"\\?\HID#VID_1462&PID_7D25&Col02#SERIAL", r"\\?\HID#VID_046D&PID_0AAA#x", "vid_"].map(String::from);
        assert_eq!(usb_parts(&names), (vec!["MSI"], "vid_26ce&pid_01a2, vid_1462&pid_7d25".into()));
        assert_eq!(usb_parts(&[]), (vec![], "none".into()));
    }

    #[test]
    fn a_board_without_a_usb_controller_is_sent_to_openrgb() {
        assert_eq!(board_maker("Micro-Star International Co., Ltd. B350 TOMAHAWK (MS-7A34)"), Some("MSI"));
        assert_eq!((board_maker("ASUSTeK COMPUTER INC. PRIME B350"), board_maker("Biostar B550")), (Some("Asus"), None));
        assert_eq!(needs_openrgb(&["Corsair"], Some("MSI"), false), ["Corsair", "MSI"]);
        assert_eq!(needs_openrgb(&["Corsair", "MSI"], Some("MSI"), true), ["Corsair"]);
        assert_eq!(needs_openrgb(&["Asus"], Some("Asus"), false), ["Asus"]);
    }

    #[test]
    fn the_engine_stops_without_ever_touching_lights_it_was_not_given() {
        let e = Engine::default();
        e.start(|| None);
        e.feed(Pc { heat: Some(50.0), load: 0.1 });
        let from = Instant::now();
        e.stop();
        assert!(from.elapsed() < Duration::from_millis(900));
        assert!(!e.status().looked);
    }

    #[test]
    #[ignore = "changes the real lights: PLAY_REAL_LIGHTS=yes, EFFECT, COLORS (#rrggbb,...) and SECS"]
    fn real_lights_play() {
        let var = |n: &str| std::env::var(n).ok();
        // Running every ignored test must never reach the lights. The app would not notice that they changed.
        if var("PLAY_REAL_LIGHTS").as_deref() != Some("yes") {
            return println!("Left alone. Set PLAY_REAL_LIGHTS=yes to change the real lights.");
        }
        let mut colors = var("COLORS").unwrap_or("#ff0000".into()).split(',').map(String::from).collect::<Vec<_>>();
        let light = Light {
            effect: serde_json::from_value(var("EFFECT").unwrap_or("rainbow".into()).into()).unwrap(),
            color: colors.remove(0),
            more: colors,
            ..Default::default()
        };
        light.validate().unwrap();
        let e = Engine::default();
        e.start(|| Some("Gigabyte Technology Co., Ltd. B760M GAMING DDR4".into()));
        e.want(Lights { on: true, light, ..Default::default() });
        thread::sleep(Duration::from_secs_f64(var("SECS").and_then(|s| s.parse().ok()).unwrap_or(5.0)));
        println!("{}", serde_json::to_string_pretty(&e.status()).unwrap());
        e.stop();
        assert_eq!(e.status().problem, None);
    }
}
