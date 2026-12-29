//! Shelly smart plugs, read over the home network with their local HTTP interface.
use crate::settings::local_address;
use serde_json::Value;
use std::time::Duration;

/// Gen 2+ switches and PM Minis report `apower`; Gen 1 plugs report `meters[0].power`.
fn parse_watts(body: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(body).ok()?;
    let watts = v["apower"].as_f64().or_else(|| v["meters"][0]["power"].as_f64())?;
    (watts.is_finite() && watts >= 0.0).then_some(watts)
}

pub fn read(address: &str) -> Result<f64, String> {
    let addr = local_address(address)?;
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .max_redirects(0)
            .proxy(None)
            .build(),
    );
    let mut answered = false;
    for path in ["rpc/Switch.GetStatus?id=0", "rpc/PM1.GetStatus?id=0", "status"] {
        match agent.get(format!("http://{addr}/{path}")).call() {
            Ok(mut res) => {
                answered = true;
                let body = res.body_mut().with_config().limit(64 * 1024).read_to_string();
                if let Some(w) = body.ok().as_deref().and_then(parse_watts) {
                    return Ok(w);
                }
            }
            Err(ureq::Error::StatusCode(401)) => {
                return Err("The plug asks for a password. Turn off its local login to use it here.".into());
            }
            Err(ureq::Error::StatusCode(_)) => answered = true,
            Err(_) => break,
        }
    }
    Err(if answered {
        format!("{addr} answered, but not like a Shelly plug with power metering")
    } else {
        format!("No answer from {addr}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn reads_both_generations() {
        assert_eq!(parse_watts(r#"{"id":0,"output":true,"apower":123.4,"voltage":231.0}"#), Some(123.4));
        assert_eq!(parse_watts(r#"{"meters":[{"power":87.5,"is_valid":true}]}"#), Some(87.5));
    }

    #[test]
    fn anything_else_is_not_a_reading() {
        for body in ["", "<html>", "{}", r#"{"apower":null}"#, r#"{"apower":-5}"#, r#"{"meters":[]}"#] {
            assert_eq!(parse_watts(body), None, "{body}");
        }
    }

    #[test]
    fn public_addresses_are_never_contacted() {
        assert!(read("8.8.8.8").unwrap_err().contains("home network"));
    }

    /// Talks to a stand-in plug on this PC's own private address.
    #[test]
    fn reads_a_plug_over_http() {
        let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        // connect() on UDP only picks a route; nothing is sent.
        if probe.connect("192.168.255.254:9").is_err() {
            return;
        }
        let ip = probe.local_addr().unwrap().ip();
        if local_address(&ip.to_string()).is_err() {
            return;
        }
        let server = std::net::TcpListener::bind((ip, 0)).unwrap();
        let addr = server.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let _ = s.read(&mut [0; 1024]);
            let body = r#"{"apower":61.2}"#;
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        });
        assert_eq!(read(&addr), Ok(61.2));
    }
}
