use std::io;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bia_core::system::FirewallState;
use serde::Deserialize;

pub const RULE_NAME: &str = "BiaManager";
const ELEVATION_DECLINED_EXIT: i32 = 2;
const VERBATIM_PATH_PREFIX: &str = r"\\?\";
const BYTE_ORDER_MARK: char = '\u{feff}';

const ENABLED_TRUE: u32 = 1;
const DIRECTION_INBOUND: u32 = 1;
const ACTION_ALLOW: u32 = 2;
const ACTION_BLOCK: u32 = 4;
const PROFILE_ANY: u32 = 0;
const PROFILE_DOMAIN: u32 = 1;
const PROFILE_PRIVATE: u32 = 2;
const PROFILE_PUBLIC: u32 = 4;
const NETWORK_PUBLIC: u32 = 0;
const NETWORK_PRIVATE: u32 = 1;
const NETWORK_DOMAIN: u32 = 2;

const LIST_SCRIPT_BODY: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$lookupErrors = @()
$filters = @(Get-NetFirewallApplicationFilter -Program $program -ErrorAction SilentlyContinue -ErrorVariable lookupErrors)
$failures = @($lookupErrors | Where-Object { $_.CategoryInfo.Category -ne 'ObjectNotFound' })
if ($failures.Count -gt 0) { throw $failures[0] }
$rules = @($filters | ForEach-Object {
    $rule = $_ | Get-NetFirewallRule
    $port = $rule | Get-NetFirewallPortFilter
    [pscustomobject]@{
        Program = $_.Program
        Enabled = [int]$rule.Enabled
        Direction = [int]$rule.Direction
        Action = [int]$rule.Action
        Profile = [int]$rule.Profile
        Protocol = [string]$port.Protocol
    }
})
$networks = @(Get-NetConnectionProfile -ErrorAction SilentlyContinue | ForEach-Object { [int]$_.NetworkCategory })
ConvertTo-Json -InputObject @{ ActiveNetworks = $networks; Rules = $rules } -Compress -Depth 4
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleAction {
    Allow,
    Block,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirewallRule {
    pub is_enabled: bool,
    pub is_inbound: bool,
    pub applies_to_tcp: bool,
    pub is_on_active_network: bool,
    pub program: String,
    pub action: RuleAction,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany<T> {
    Many(Vec<T>),
    One(T),
}

impl<T> OneOrMany<T> {
    fn into_vec(self) -> Vec<T> {
        match self {
            Self::Many(items) => items,
            Self::One(item) => vec![item],
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listing {
    active_networks: Option<OneOrMany<u32>>,
    rules: Option<OneOrMany<ListedRule>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedRule {
    #[serde(default)]
    program: String,
    enabled: u32,
    direction: u32,
    action: u32,
    profile: u32,
    #[serde(default)]
    protocol: String,
}

fn action_from_code(code: u32) -> RuleAction {
    match code {
        ACTION_ALLOW => RuleAction::Allow,
        ACTION_BLOCK => RuleAction::Block,
        _ => RuleAction::Other,
    }
}

fn profiles_of_networks(networks: &[u32]) -> u32 {
    networks.iter().fold(0, |profiles, network| {
        profiles
            | match *network {
                NETWORK_PUBLIC => PROFILE_PUBLIC,
                NETWORK_PRIVATE => PROFILE_PRIVATE,
                NETWORK_DOMAIN => PROFILE_DOMAIN,
                _ => 0,
            }
    })
}

fn is_on_active_profiles(rule_profile: u32, active_profiles: u32) -> bool {
    active_profiles == 0 || rule_profile == PROFILE_ANY || rule_profile & active_profiles != 0
}

fn is_tcp_protocol(protocol: &str) -> bool {
    ["tcp", "any", "6"]
        .iter()
        .any(|name| protocol.eq_ignore_ascii_case(name))
}

pub fn parse_rules(json: &str) -> Result<Vec<FirewallRule>, serde_json::Error> {
    let listing: Listing = serde_json::from_str(json.trim().trim_start_matches(BYTE_ORDER_MARK))?;
    let networks = listing
        .active_networks
        .map(OneOrMany::into_vec)
        .unwrap_or_default();
    let active_profiles = profiles_of_networks(&networks);
    let rules = listing.rules.map(OneOrMany::into_vec).unwrap_or_default();
    Ok(rules
        .into_iter()
        .map(|rule| FirewallRule {
            is_enabled: rule.enabled == ENABLED_TRUE,
            is_inbound: rule.direction == DIRECTION_INBOUND,
            applies_to_tcp: is_tcp_protocol(&rule.protocol),
            is_on_active_network: is_on_active_profiles(rule.profile, active_profiles),
            program: rule.program,
            action: action_from_code(rule.action),
        })
        .collect())
}

fn to_backslashes(path: &str) -> String {
    path.trim()
        .trim_start_matches(VERBATIM_PATH_PREFIX)
        .replace('/', r"\")
}

fn normalize_program(path: &str) -> String {
    to_backslashes(path).to_lowercase()
}

pub fn assess_rules(rules: &[FirewallRule], exe: &Path) -> FirewallState {
    let program = normalize_program(&exe.to_string_lossy());
    let actions: Vec<RuleAction> = rules
        .iter()
        .filter(|rule| {
            rule.is_enabled
                && rule.is_inbound
                && rule.applies_to_tcp
                && rule.is_on_active_network
                && normalize_program(&rule.program) == program
        })
        .map(|rule| rule.action)
        .collect();
    if actions.contains(&RuleAction::Block) {
        return FirewallState::Blocked;
    }
    if actions.contains(&RuleAction::Allow) {
        return FirewallState::Open;
    }
    FirewallState::Missing
}

pub fn list_script(exe: &Path) -> String {
    let program = to_backslashes(&exe.to_string_lossy()).replace('\'', "''");
    format!("$program = '{program}'\n{LIST_SCRIPT_BODY}")
}

pub fn list_args(exe: &Path) -> Vec<String> {
    [
        "-NoProfile",
        "-NonInteractive",
        "-EncodedCommand",
        &encode_powershell(&list_script(exe)),
    ]
    .map(str::to_owned)
    .to_vec()
}

pub fn allow_script(exe: &Path, ports: &[u16]) -> String {
    let program = exe.display().to_string().replace('\'', "''");
    let ports = ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "$program = '{program}'\n\
         netsh advfirewall firewall delete rule name=all dir=in \"program=$program\" | Out-Null\n\
         netsh advfirewall firewall add rule name={RULE_NAME} dir=in action=allow \"program=$program\" enable=yes profile=any protocol=TCP \"localport={ports}\"\n\
         exit $LASTEXITCODE\n"
    )
}

fn encode_powershell(script: &str) -> String {
    let utf16_le: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    STANDARD.encode(utf16_le)
}

pub fn elevated_args(script: &str) -> Vec<String> {
    let encoded = encode_powershell(script);
    let launch = format!(
        "try {{ $process = Start-Process -FilePath powershell.exe -Verb RunAs -Wait -PassThru \
         -WindowStyle Hidden -ErrorAction Stop \
         -ArgumentList '-NoProfile','-EncodedCommand','{encoded}' }} \
         catch {{ exit {ELEVATION_DECLINED_EXIT} }}; exit $process.ExitCode"
    );
    ["-NoProfile", "-NonInteractive", "-Command", &launch]
        .map(str::to_owned)
        .to_vec()
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Output};

    use bia_core::system::FirewallState;

    use super::{
        ELEVATION_DECLINED_EXIT, allow_script, assess_rules, elevated_args, list_args, parse_rules,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run(program: &str, args: &[String]) -> io::Result<Output> {
        Command::new(program)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    }

    pub fn check(exe: &Path) -> io::Result<FirewallState> {
        let output = run("powershell.exe", &list_args(exe))?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "The firewall listing exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let rules = parse_rules(&text).map_err(io::Error::other)?;
        Ok(assess_rules(&rules, exe))
    }

    pub fn open_for_phones(exe: &Path, ports: &[u16]) -> io::Result<FirewallState> {
        let output = run("powershell.exe", &elevated_args(&allow_script(exe, ports)))?;
        match output.status.code() {
            Some(0) => check(exe),
            Some(ELEVATION_DECLINED_EXIT) => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            _ => Err(io::Error::other(format!(
                "The elevated netsh run exited with {}",
                output.status
            ))),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io;
    use std::path::Path;

    use bia_core::system::FirewallState;

    fn unsupported() -> io::Error {
        io::Error::from(io::ErrorKind::Unsupported)
    }

    pub fn check(_exe: &Path) -> io::Result<FirewallState> {
        Err(unsupported())
    }

    pub fn open_for_phones(_exe: &Path, _ports: &[u16]) -> io::Result<FirewallState> {
        Err(unsupported())
    }
}

pub fn check(exe: &Path) -> io::Result<FirewallState> {
    platform::check(exe)
}

pub fn open_for_phones(exe: &Path, ports: &[u16]) -> io::Result<FirewallState> {
    platform::open_for_phones(exe, ports)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const EXE: &str = r"C:\Users\Club\bia-manager.exe";
    const BLOCK_LISTING: &str = r#"{"ActiveNetworks":[0],"Rules":[{"Program":"C:\\Users\\Club\\bia-manager.exe","Enabled":1,"Direction":1,"Action":4,"Profile":4,"Protocol":"TCP"},{"Program":"C:\\Users\\Club\\bia-manager.exe","Enabled":1,"Direction":1,"Action":4,"Profile":4,"Protocol":"UDP"}]}"#;
    const ALLOW_LISTING: &str = r#"{"ActiveNetworks":[1],"Rules":[{"Program":"C:\\Users\\Club\\bia-manager.exe","Enabled":1,"Direction":1,"Action":2,"Profile":2,"Protocol":"Any"}]}"#;
    const EMPTY_LISTING: &str = r#"{"ActiveNetworks":[1],"Rules":[]}"#;

    fn block() -> FirewallRule {
        FirewallRule {
            is_enabled: true,
            is_inbound: true,
            applies_to_tcp: true,
            is_on_active_network: true,
            program: EXE.to_owned(),
            action: RuleAction::Block,
        }
    }

    fn allow() -> FirewallRule {
        FirewallRule {
            action: RuleAction::Allow,
            ..block()
        }
    }

    fn assess(rules: &[FirewallRule]) -> FirewallState {
        assess_rules(rules, &PathBuf::from(EXE))
    }

    fn assess_listing(json: &str) -> FirewallState {
        assess(&parse_rules(json).unwrap())
    }

    #[test]
    fn each_rule_of_the_powershell_listing_becomes_one_rule() {
        assert_eq!(
            parse_rules(BLOCK_LISTING).unwrap(),
            vec![
                block(),
                FirewallRule {
                    applies_to_tcp: false,
                    ..block()
                }
            ]
        );
    }

    #[test]
    fn the_numeric_codes_of_the_listing_are_read_whatever_the_display_language() {
        let json = r#"{"ActiveNetworks":[1],"Rules":[
            {"Program":"A","Enabled":2,"Direction":2,"Action":2,"Profile":2,"Protocol":"Any"},
            {"Program":"B","Enabled":1,"Direction":1,"Action":0,"Profile":2,"Protocol":"6"}
        ]}"#;
        assert_eq!(
            parse_rules(json).unwrap(),
            vec![
                FirewallRule {
                    is_enabled: false,
                    is_inbound: false,
                    applies_to_tcp: true,
                    is_on_active_network: true,
                    program: "A".to_owned(),
                    action: RuleAction::Allow,
                },
                FirewallRule {
                    is_enabled: true,
                    is_inbound: true,
                    applies_to_tcp: true,
                    is_on_active_network: true,
                    program: "B".to_owned(),
                    action: RuleAction::Other,
                },
            ]
        );
    }

    #[test]
    fn a_listing_with_no_rule_or_no_network_is_read() {
        assert_eq!(
            [
                parse_rules(EMPTY_LISTING).unwrap(),
                parse_rules(r#"{"ActiveNetworks":null,"Rules":null}"#).unwrap(),
                parse_rules("{}").unwrap(),
            ],
            [vec![], vec![], vec![]]
        );
    }

    #[test]
    fn a_rule_or_network_that_powershell_left_out_of_an_array_is_read() {
        let json = r#"{"ActiveNetworks":2,"Rules":{"Program":"C:\\a.exe","Enabled":1,"Direction":1,"Action":2,"Profile":1,"Protocol":"TCP"}}"#;
        assert_eq!(
            parse_rules(json).unwrap(),
            vec![FirewallRule {
                program: r"C:\a.exe".to_owned(),
                action: RuleAction::Allow,
                ..block()
            }]
        );
    }

    #[test]
    fn a_byte_order_mark_and_the_trailing_newline_of_the_output_are_skipped() {
        assert_eq!(
            parse_rules(&format!("\u{feff}{EMPTY_LISTING}\r\n")).unwrap(),
            vec![]
        );
    }

    #[test]
    fn output_that_is_not_the_listing_is_an_error() {
        assert_eq!(
            ["", "Get-NetFirewallRule : Access denied", "null"]
                .map(|text| parse_rules(text).is_err()),
            [true; 3]
        );
    }

    #[test]
    fn a_rule_is_on_the_network_the_pc_is_connected_to_only_when_its_profile_covers_it() {
        let rule = |profile: u32, networks: &str| {
            parse_rules(&format!(
                r#"{{"ActiveNetworks":{networks},"Rules":[{{"Program":"{p}","Enabled":1,"Direction":1,"Action":2,"Profile":{profile},"Protocol":"TCP"}}]}}"#,
                p = EXE.replace('\\', r"\\")
            ))
            .unwrap()[0]
                .is_on_active_network
        };
        assert_eq!(
            [
                rule(4, "[0]"),
                rule(2, "[0]"),
                rule(0, "[0]"),
                rule(65535, "[1]"),
                rule(6, "[0,2]"),
                rule(1, "[0,1]"),
                rule(2, "[]"),
            ],
            [true, false, true, true, true, false, true]
        );
    }

    #[test]
    fn a_blocking_inbound_rule_for_the_program_wins_over_an_allow_rule() {
        assert_eq!(assess(&[allow(), block()]), FirewallState::Blocked);
    }

    #[test]
    fn an_enabled_inbound_allow_rule_for_the_program_opens_it_whatever_the_letter_case() {
        assert_eq!(
            assess(&[FirewallRule {
                program: r"c:\users\club\BIA-MANAGER.EXE".to_owned(),
                ..allow()
            }]),
            FirewallState::Open
        );
    }

    #[test]
    fn a_program_with_no_usable_rule_is_missing() {
        assert_eq!(
            [
                assess(&[]),
                assess(&[FirewallRule {
                    is_enabled: false,
                    ..block()
                }]),
                assess(&[FirewallRule {
                    is_inbound: false,
                    ..block()
                }]),
                assess(&[FirewallRule {
                    applies_to_tcp: false,
                    ..block()
                }]),
                assess(&[FirewallRule {
                    is_on_active_network: false,
                    ..block()
                }]),
                assess(&[FirewallRule {
                    program: r"C:\Other\bia-manager.exe".to_owned(),
                    ..block()
                }]),
                assess(&[FirewallRule {
                    program: "Any".to_owned(),
                    ..allow()
                }]),
            ],
            [FirewallState::Missing; 7]
        );
    }

    #[test]
    fn the_verbatim_prefix_and_forward_slashes_of_the_running_path_still_match() {
        assert_eq!(
            assess_rules(&[block()], Path::new(r"\\?\C:\Users\Club\bia-manager.exe")),
            FirewallState::Blocked
        );
        assert_eq!(
            assess_rules(&[block()], Path::new("C:/Users/Club/bia-manager.exe")),
            FirewallState::Blocked
        );
    }

    #[test]
    fn a_listing_with_a_blocking_rule_is_blocked_an_allowing_one_open_and_an_empty_one_missing() {
        assert_eq!(
            [
                assess_listing(BLOCK_LISTING),
                assess_listing(ALLOW_LISTING),
                assess_listing(EMPTY_LISTING),
            ],
            [
                FirewallState::Blocked,
                FirewallState::Open,
                FirewallState::Missing
            ]
        );
    }

    #[test]
    fn a_disabled_rule_and_an_allow_rule_on_another_network_do_not_count() {
        let disabled_block = BLOCK_LISTING.replace("\"Enabled\":1", "\"Enabled\":2");
        let allow_on_public = ALLOW_LISTING.replace("[1]", "[0]");
        assert_eq!(
            [
                assess_listing(&disabled_block),
                assess_listing(&allow_on_public)
            ],
            [FirewallState::Missing; 2]
        );
    }

    #[test]
    fn the_listing_script_looks_up_the_program_and_escapes_its_quotes() {
        let script = list_script(Path::new(r"\\?\C:\Bia's Club\bia-manager.exe"));
        assert_eq!(
            (
                script.starts_with("$program = 'C:\\Bia''s Club\\bia-manager.exe'\n"),
                script.contains("Get-NetFirewallApplicationFilter -Program $program"),
                script.contains("Get-NetFirewallRule"),
                script.contains("Get-NetFirewallPortFilter"),
                script.contains("Get-NetConnectionProfile"),
                script.contains("ConvertTo-Json"),
            ),
            (true, true, true, true, true, true)
        );
    }

    #[test]
    fn the_listing_runs_as_an_encoded_powershell_command() {
        let exe = Path::new(EXE);
        assert_eq!(
            list_args(exe),
            [
                "-NoProfile".to_owned(),
                "-NonInteractive".to_owned(),
                "-EncodedCommand".to_owned(),
                encode_powershell(&list_script(exe)),
            ]
        );
    }

    #[test]
    fn the_script_deletes_the_inbound_rules_of_the_program_then_allows_both_ports() {
        assert_eq!(
            allow_script(Path::new(r"C:\Bia's Club\bia-manager.exe"), &[8686, 8687]),
            "$program = 'C:\\Bia''s Club\\bia-manager.exe'\n\
             netsh advfirewall firewall delete rule name=all dir=in \"program=$program\" | Out-Null\n\
             netsh advfirewall firewall add rule name=BiaManager dir=in action=allow \"program=$program\" enable=yes profile=any protocol=TCP \"localport=8686,8687\"\n\
             exit $LASTEXITCODE\n"
        );
    }

    #[test]
    fn a_powershell_script_is_encoded_as_utf16_le_base64() {
        assert_eq!(
            [encode_powershell("a"), encode_powershell("\u{110}")],
            ["YQA=", "EAE="]
        );
    }

    #[test]
    fn the_elevated_launch_runs_the_encoded_script_as_administrator_and_waits() {
        let script = allow_script(Path::new(EXE), &[8686]);
        let args = elevated_args(&script);
        let launch = &args[3];
        let encoded = encode_powershell(&script);
        assert_eq!(
            (
                &args[..3],
                launch.contains("Start-Process -FilePath powershell.exe -Verb RunAs -Wait"),
                launch.contains(&format!("'-EncodedCommand','{encoded}'")),
                launch.contains("catch { exit 2 }; exit $process.ExitCode"),
                args.len(),
            ),
            (
                &[
                    "-NoProfile".to_owned(),
                    "-NonInteractive".to_owned(),
                    "-Command".to_owned()
                ][..],
                true,
                true,
                true,
                4,
            )
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn an_os_without_the_windows_firewall_reports_unsupported() {
        assert_eq!(
            [
                check(Path::new("/bin/bia-manager")).unwrap_err().kind(),
                open_for_phones(Path::new("/bin/bia-manager"), &[8686])
                    .unwrap_err()
                    .kind(),
            ],
            [io::ErrorKind::Unsupported; 2]
        );
    }
}
