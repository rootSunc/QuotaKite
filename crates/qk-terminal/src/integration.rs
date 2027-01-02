//! Profile and Cursor integration are explicit edits. Launching a client
//! never installs a wrapper or modifies a user's hooks.
use super::*;

pub const CURSOR_EVENTS: [&str; 4] = ["sessionStart", "beforeSubmitPrompt", "stop", "sessionEnd"];
pub(crate) fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub(crate) fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
pub(crate) fn command(p: Platform, binary: &str) -> String {
    if p == Platform::Mac {
        quote(binary)
    } else {
        format!("\"{binary}\"")
    }
}
fn markers(p: Platform) -> (String, String, &'static str) {
    let nl = if p == Platform::Mac { "\n" } else { "\r\n" };
    (
        format!("{nl}# >>> QuotaKite terminal >>>{nl}"),
        format!("# <<< QuotaKite terminal <<<{nl}"),
        nl,
    )
}
pub fn installed(p: Platform, profile: &str) -> (bool, bool) {
    let (start, _, nl) = markers(p);
    let installed = profile.contains(&start);
    (
        installed,
        installed && !profile.contains(&format!("{start}# v2{nl}")),
    )
}
pub fn block(p: Platform, binary: &str) -> String {
    let (start, end, nl) = markers(p);
    let mut lines = vec!["# v2".to_string()];
    for name in policy::COMMANDS {
        let n = if name == "opencode" { 2 } else { 1 };
        if p == Platform::Mac {
            let path = quote(binary);
            lines.push(format!(
                r#"if ! alias {name} >/dev/null 2>&1 && ! typeset -f {name} >/dev/null 2>&1; then
  function {name} {{
    if [ -t 0 ] && [ -t 1 ] && [ -x {path} ] && [ "$#" -le {n} ]; then
      {path} --terminal {name} "$@"
    else
      command {name} "$@"
    fi
  }}
fi"#
            ));
        } else {
            let path = ps_quote(binary);
            lines.push(format!(r#"if (!(Test-Path Function:\{name}) -and !(Test-Path Alias:\{name})) {{
    function global:{name} {{
        $tool = Get-Command {name} -CommandType Application -ErrorAction Stop | Select-Object -First 1
        if ($MyInvocation.ExpectingInput) {{
            $input | & $tool.Source @args
        }} elseif ($args.Count -le {n} -and $tool.Extension -eq '.exe' -and (Test-Path -LiteralPath {path})) {{
            & {path} {name} $tool.Source @args
        }} else {{
            & $tool.Source @args
        }}
    }}
}}"#));
        }
    }
    start + &lines.join("\n").replace('\n', nl) + nl + &end
}
pub fn edit(p: Platform, profile: &str, binary: &str, install: bool) -> io::Result<String> {
    let (start, end, _) = markers(p);
    let replacement = if install {
        block(p, binary)
    } else {
        String::new()
    };
    if !profile.contains(&start) && !profile.contains(&end) {
        return Ok(profile.to_owned() + &replacement);
    }
    if profile.matches(&start).count() != 1 || profile.matches(&end).count() != 1 {
        return Err(invalid());
    }
    let (prefix, body) = profile.split_once(&start).ok_or_else(invalid)?;
    let (_, suffix) = body.split_once(&end).ok_or_else(invalid)?;
    Ok(prefix.to_owned() + &replacement + suffix)
}
fn original(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(meta) if link(&meta) || !meta.is_file() => Err(invalid()),
        Ok(_) => fs::read(path).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn update(path: &Path, old: Option<Vec<u8>>, data: &[u8]) -> io::Result<()> {
    if original(path)? != old {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if old.as_deref() == Some(data) {
        return Ok(());
    }
    write(path, data, old.is_some())
}
pub fn set_profile(p: Platform, path: &Path, binary: &str, install: bool) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(invalid());
    }
    let path = if p == Platform::Mac && path.is_symlink() {
        path.canonicalize()?
    } else {
        path.to_owned()
    };
    let old = original(&path)?;
    let raw = old.as_deref().unwrap_or_default();
    let data = if p == Platform::Windows
        && (raw.starts_with(&[255, 254]) || raw.starts_with(&[254, 255]))
    {
        if !raw.len().is_multiple_of(2) {
            return Err(invalid());
        }
        let little = raw[0] == 255;
        let words: Vec<_> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| {
                if little {
                    u16::from_le_bytes(*b)
                } else {
                    u16::from_be_bytes(*b)
                }
            })
            .collect();
        let text = String::from_utf16(&words).map_err(|_| invalid())?;
        let mut bytes = raw[..2].to_vec();
        bytes.extend(
            edit(p, &text, binary, install)?
                .encode_utf16()
                .flat_map(|u| {
                    if little {
                        u.to_le_bytes()
                    } else {
                        u.to_be_bytes()
                    }
                }),
        );
        bytes
    } else {
        let mut bytes = Vec::new();
        if old.is_none() && p == Platform::Windows {
            bytes.extend_from_slice(b"\xef\xbb\xbf")
        }
        bytes.extend(
            edit(
                p,
                std::str::from_utf8(raw).map_err(|_| invalid())?,
                binary,
                install,
            )?
            .as_bytes(),
        );
        bytes
    };
    update(&path, old, &data)
}
fn hook_command(p: Platform, binary: &str, event: &str) -> String {
    format!("{} --quota-hook cursor-{event}", command(p, binary))
}
pub fn connected(p: Platform, path: &Path, binary: &str) -> bool {
    let Some(v) = read(path) else { return false };
    CURSOR_EVENTS.iter().all(|e| {
        let cmd = hook_command(p, binary, e);
        v["hooks"][e]
            .as_array()
            .is_some_and(|list| list.iter().any(|entry| entry["command"] == cmd))
    })
}
pub fn set_cursor(p: Platform, path: &Path, binary: &str, install: bool) -> io::Result<()> {
    if binary.is_empty() {
        return Err(invalid());
    }
    let old = original(path)?;
    let mut v: Value = match &old {
        None => json!({"version":1}),
        Some(bytes) => {
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?
        }
    };
    let root = v.as_object_mut().ok_or_else(invalid)?;
    if let Some(version) = root.get("version")
        && !(p == Platform::Windows && version.is_null())
        && version.as_f64() != Some(1.)
        && version != "1"
    {
        return Err(invalid());
    }
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    if p == Platform::Windows && hooks.is_null() {
        *hooks = json!({})
    }
    let hooks = hooks.as_object_mut().ok_or_else(invalid)?;
    for event in CURSOR_EVENTS {
        let cmd = hook_command(p, binary, event);
        let list = hooks.entry(event).or_insert_with(|| json!([]));
        if p == Platform::Windows && list.is_null() {
            *list = json!([])
        }
        let list = list.as_array_mut().ok_or_else(invalid)?;
        if !list.iter().all(Value::is_object) {
            return Err(invalid());
        }
        list.retain(|entry| entry["command"] != cmd);
        if install {
            list.push(json!({"command":cmd}))
        }
        if list.is_empty() {
            hooks.remove(event);
        }
    }
    update(path, old, &serde_json::to_vec_pretty(&v)?)
}
