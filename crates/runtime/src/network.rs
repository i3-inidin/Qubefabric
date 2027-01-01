//! Prepares the network of a Cube: only the internal loopback device, and
//! everything on it that is meant for others leads to the endpoint.
//!
//! The program in the Cube has no rights in this network. It cannot undo any
//! of this.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::os::unix::fs::{PermissionsExt, lchown};
use std::path::Path;
use std::process::{Command, Stdio};

use qf_flow::{
    NAMES_PORT, OWN_ADDRESS, PARCELS_PORT, RESOLVER, SERVICES, TAKEOVER_PORT, open_hall,
};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::thread::{LinkNameSpaceType, move_into_link_name_space};

/// Fixed places. A search path could be changed to point to other programs.
const IP: [&str; 2] = ["/usr/sbin/ip", "/usr/bin/ip"];
const NFT: [&str; 2] = ["/usr/sbin/nft", "/usr/bin/nft"];
/// The first port that everybody may use. Every network has a setting of its own,
/// and the kernel shows that of whoever asks.
const LOW_PORTS: &str = "/proc/sys/net/ipv4/ip_unprivileged_port_start";
/// Says `0` if the kernel knows IPv6 and nobody has turned it off.
const LONG_OFF: &str = "/proc/sys/net/ipv6/conf/lo/disable_ipv6";
/// The address of a Cube for connections to others with IPv6. It is the same in each
/// of them and never leaves it. Programs prefer IPv4 as long as there is a choice,
/// because this one belongs to no network.
const LONG_ADDRESS: &str = "fd51:7562:6500::1";

/// Whether the needed programs are installed.
pub(crate) fn check() -> Result<(), Failure> {
    find(IP, "iproute2").and_then(|_| find(NFT, "nftables"))?;
    Ok(())
}

/// Moves this thread into the network of a process. All programs started by
/// this thread work there as well. There is no way back.
pub(crate) fn enter(process: i32) -> Result<(), Failure> {
    let what = "cannot enter the network of the Cube";
    let network = File::open(format!("/proc/{process}/ns/net"));
    let network = network.or_fail(ErrorCode::Unavailable, what)?;
    move_into_link_name_space(
        std::os::fd::AsFd::as_fd(&network),
        Some(LinkNameSpaceType::Network),
    )
    .or_fail(ErrorCode::Unavailable, what)
}

/// Sets up addresses and redirections in the network of this thread.
pub(crate) fn prepare() -> Result<(), Failure> {
    // On this device, the whole range then belongs to the Cube.
    let own = OWN_ADDRESS.to_string();
    let range = format!("{own}/15");
    for words in [
        &["link", "set", "dev", "lo", "up"][..],
        &["address", "add", &range, "dev", "lo"],
        // Addresses on the internet lead to the endpoint as well. It says no, or
        // takes the data to the gateway. As `local`, the endpoint can answer single
        // parcels from the address they were sent to.
        &["route", "add", "local", "default", "dev", "lo", "src", &own],
    ] {
        let mut ip = Command::new(find(IP, "iproute2")?);
        ip.args(words);
        run(ip, "")?;
    }
    let long = has_long();
    if long {
        let own = format!("{LONG_ADDRESS}/128");
        for words in [
            // Nobody else can have it here. While the kernel looks for others, which takes
            // a moment on a busy server, no route may use it.
            &["address", "add", &own, "dev", "lo", "nodad"][..],
            // The kernel refuses any other kind of route over this device.
            &[
                "route",
                "add",
                "local",
                "::/0",
                "dev",
                "lo",
                "src",
                LONG_ADDRESS,
            ],
        ] {
            let mut ip = Command::new(find(IP, "iproute2")?);
            ip.arg("-6").args(words);
            run(ip, "")?;
        }
    }
    // Nobody else uses this network, so its low ports need no special right. Without
    // this, a program could only have them with rights that no Cube gets.
    fs::write(LOW_PORTS, "0").or_fail(ErrorCode::Unavailable, "cannot open the low ports")?;
    let mut nft = Command::new(find(NFT, "nftables")?);
    nft.args(["-f", "-"]);
    let mut rules = rules();
    if long {
        rules.push_str(&long_rules());
    }
    run(nft, &rules)
}

/// Connections to others go to the endpoint, and so do all questions for names, unless
/// another Cube is asked.
/// The kernel remembers the original address. Everything else that would leave the
/// Cube is refused at once, so that no program waits in vain.
fn rules() -> String {
    format!(
        "table ip qubefabric {{\n\
         chain out {{\n\
         type nat hook output priority -100; policy accept;\n\
         ip daddr {{ 127.0.0.0/8, {OWN_ADDRESS} }} accept\n\
         tcp dport 1-65535 redirect to :{TAKEOVER_PORT}\n\
         ip daddr != {SERVICES}/16 udp dport 53 redirect to :{NAMES_PORT}\n\
         }}\n\
         chain leave {{ }}\n\
         chain arrive {{ }}\n\
         chain parcels {{\n\
         type filter hook prerouting priority -150; policy accept;\n\
         ip daddr != {{ 127.0.0.0/8, {OWN_ADDRESS} }} meta l4proto udp jump arrive\n\
         }}\n\
         chain rest {{\n\
         type filter hook output priority 0; policy accept;\n\
         ip daddr {{ 127.0.0.0/8, {SERVICES}/15 }} accept\n\
         meta l4proto udp jump leave\n\
         reject with icmp type admin-prohibited\n\
         }}\n\
         }}\n"
    )
}

/// Single parcels (UDP) go to the endpoint as long as the Cube may send any at all.
/// Otherwise the kernel refuses them at once: without connections, a program would
/// wait for an answer in vain.
pub(crate) fn let_parcels(permitted: bool) -> Result<(), Failure> {
    let mut rules = String::new();
    for (family, place) in [("ip", "127.0.0.1"), ("ip6", "[::1]")] {
        if family == "ip6" && !has_long() {
            continue;
        }
        rules.push_str(&parcel_rules(family, place, permitted));
    }
    let mut nft = Command::new(find(NFT, "nftables")?);
    nft.args(["-f", "-"]);
    run(nft, &rules)
}

fn parcel_rules(family: &str, place: &str, permitted: bool) -> String {
    let table = format!("{family} qubefabric");
    let open = if permitted {
        format!(
            "add rule {table} leave accept\n\
             add rule {table} arrive meta l4proto udp tproxy to {place}:{PARCELS_PORT} accept\n"
        )
    } else {
        String::new()
    };
    format!("flush chain {table} leave\nflush chain {table} arrive\n{open}")
}

/// Opens the places in the network of this thread at which the endpoint gets them.
pub(crate) fn open_halls() -> Result<Vec<UdpSocket>, Failure> {
    let mut places: Vec<IpAddr> = vec![Ipv4Addr::UNSPECIFIED.into()];
    if has_long() {
        places.push(Ipv6Addr::UNSPECIFIED.into());
    }
    let places = places.into_iter();
    places
        .map(|place| open_hall((place, PARCELS_PORT).into(), true))
        .collect::<io::Result<_>>()
        .or_fail(ErrorCode::Unavailable, "cannot listen in the Cube")
}

fn has_long() -> bool {
    fs::read_to_string(LONG_OFF).is_ok_and(|off| off.trim() == "0")
}

/// The same for IPv6. It only leads to the internet.
fn long_rules() -> String {
    format!(
        "table ip6 qubefabric {{\n\
         chain out {{\n\
         type nat hook output priority -100; policy accept;\n\
         ip6 daddr {{ ::1, {LONG_ADDRESS} }} accept\n\
         tcp dport 1-65535 redirect to :{TAKEOVER_PORT}\n\
         }}\n\
         chain leave {{ }}\n\
         chain arrive {{ }}\n\
         chain parcels {{\n\
         type filter hook prerouting priority -150; policy accept;\n\
         ip6 daddr != {{ ::1, {LONG_ADDRESS} }} meta l4proto udp jump arrive\n\
         }}\n\
         chain rest {{\n\
         type filter hook output priority 0; policy accept;\n\
         ip6 daddr {{ ::1, {LONG_ADDRESS} }} accept\n\
         meta l4proto udp jump leave\n\
         reject with icmpv6 type admin-prohibited\n\
         }}\n\
         }}\n"
    )
}

/// Tells programs in the Cube where to ask for names. The folder belongs to an
/// image, so no link in it is followed.
pub(crate) fn write_names(root: &Path, name: &Id, first_user: u32) -> io::Result<()> {
    let folder = root.join("etc");
    match folder.symlink_metadata() {
        Ok(data) if data.is_dir() => {}
        Ok(_) => return Err(io::Error::other("/etc of the image is no folder")),
        Err(_) => {
            fs::create_dir(&folder)?;
            lchown(&folder, Some(first_user), Some(first_user))?;
            fs::set_permissions(&folder, Permissions::from_mode(0o755))?;
        }
    }
    for (file, text) in [
        ("resolv.conf", format!("nameserver {RESOLVER}\n")),
        (
            "hosts",
            format!("127.0.0.1 localhost\n::1 localhost\n{OWN_ADDRESS} {name}\n"),
        ),
    ] {
        let path = folder.join(file);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        File::create_new(&path)?.write_all(text.as_bytes())?;
        lchown(&path, Some(first_user), Some(first_user))?;
        fs::set_permissions(&path, Permissions::from_mode(0o644))?;
    }
    Ok(())
}

fn find(places: [&'static str; 2], package: &str) -> Result<&'static str, Failure> {
    let mut places = places.into_iter();
    places
        .find(|place| Path::new(place).is_file())
        .ok_or_else(|| {
            let text = format!("the package {package} is not installed");
            Failure::new(ErrorCode::Unavailable, text)
        })
}

fn run(mut command: Command, input: &str) -> Result<(), Failure> {
    let what = "cannot prepare the network of the Cube";
    let mut child = command
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, what)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .or_fail(ErrorCode::Unavailable, what)?;
    }
    let output = child
        .wait_with_output()
        .or_fail(ErrorCode::Unavailable, what)?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("{what}: {}", reason.trim());
    Err(Failure::new(ErrorCode::Unavailable, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, symlink};

    #[test]
    fn everything_that_would_leave_is_taken_over_or_refused() {
        let rules = rules();
        assert!(rules.contains("ip daddr { 127.0.0.0/8, 198.19.0.1 } accept\ntcp dport"));
        assert!(rules.contains("tcp dport 1-65535 redirect to :15001"));
        assert!(rules.contains("udp dport 53 redirect to :15053"));
        assert!(rules.contains(
            "ip daddr { 127.0.0.0/8, 198.18.0.0/15 } accept\nmeta l4proto udp jump leave\nreject"
        ));
        let long = long_rules();
        assert!(long.contains("ip6 daddr { ::1, fd51:7562:6500::1 } accept\ntcp dport"));
        assert!(long.contains("accept\nmeta l4proto udp jump leave\nreject"));
        let closed = parcel_rules("ip", "127.0.0.1", false);
        assert!(closed.contains("flush chain ip qubefabric leave") && !closed.contains("accept"));
        let open = parcel_rules("ip6", "[::1]", true);
        assert!(open.contains("arrive meta l4proto udp tproxy to [::1]:15002 accept"));
    }

    #[test]
    fn files_of_the_server_are_not_changed_through_links() {
        let base = std::env::temp_dir().join(format!("qf-network-{}", std::process::id()));
        fs::create_dir_all(base.join("root/etc")).unwrap();
        fs::write(base.join("server"), "of the server").unwrap();
        symlink(base.join("server"), base.join("root/etc/hosts")).unwrap();
        let user = fs::metadata(&base).unwrap().uid();
        let name = Id::parse("app").unwrap();
        write_names(&base.join("root"), &name, user).unwrap();
        let read = |path: &str| fs::read_to_string(base.join(path)).unwrap();
        assert_eq!(read("server"), "of the server");
        assert!(read("root/etc/hosts").contains("198.19.0.1 app\n"));
        assert_eq!(read("root/etc/resolv.conf"), "nameserver 198.19.0.53\n");

        fs::remove_dir_all(base.join("root/etc")).unwrap();
        symlink(&base, base.join("root/etc")).unwrap();
        assert!(write_names(&base.join("root"), &name, user).is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
