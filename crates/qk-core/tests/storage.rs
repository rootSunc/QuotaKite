use qk_core::codec::{decode_cache, decode_settings, encode_cache, encode_settings};
use qk_core::history::Stats;
use qk_core::model::{Account, Kind, Platform, Provider, Reading, Time, Window};
use qk_core::panel::Panel;
use qk_core::settings::{Language, Settings};
use qk_core::store::{CredentialId, Store};
use qk_core::tokens::Tokens;
use serde_json::{Value, json};
use std::fs;

const MAC: &[u8] = br#"{"names":{},"hidden":[],"menuBar":{},"cursor":[],"seen":{}}"#;
const WINDOWS: &[u8] = br#"{"Names":{},"Hidden":[],"Tray":{},"Cursor":[],"Seen":{}}"#;

#[test]
fn legacy_paths_keep_account_directories_and_credential_identifiers() {
    for (platform, settings) in [(Platform::Mac, MAC), (Platform::Windows, WINDOWS)] {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let old = base.join("QuotaBar");
        let current = base.join("QuotaKite");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("settings.json"), "{}").unwrap();
        assert_eq!(Store::resolve(base, platform).unwrap().support, current);
        fs::write(old.join("settings.json"), settings).unwrap();
        let store = Store::resolve(base, platform).unwrap();
        assert_eq!(store.support, old);
        assert_eq!(store.claude_live, current.join("claude"));
        let a = Account {
            provider: Provider::GLM,
            id: "key-test@api.z.ai".into(),
            label: "Example".into(),
            home: None,
            current: false,
            desktop: false,
        };
        let cursor = Account {
            provider: Provider::Cursor,
            id: "abc".into(),
            ..a.clone()
        };
        if platform == Platform::Mac {
            assert_eq!(
                store.accounts(Provider::OpenCodeGo),
                old.join("accounts/openCodeGo")
            );
            assert_eq!(
                store.credential(&a),
                CredentialId::Keychain {
                    service: "QuotaBar-key".into(),
                    account: "glm:key-test@api.z.ai".into()
                }
            );
            assert_eq!(
                store.credential(&cursor),
                CredentialId::Keychain {
                    service: "QuotaBar-cursor".into(),
                    account: "abc".into()
                }
            );
        } else {
            assert_eq!(
                store.accounts(Provider::OpenCodeGo),
                old.join("accounts/opencodego")
            );
            assert_eq!(
                store.credential(&a),
                CredentialId::Windows("QuotaBar/key/GLM:key-test@api.z.ai".into())
            );
            assert_eq!(
                store.credential(&cursor),
                CredentialId::Windows("QuotaBar/cursor/abc".into())
            );
        }
        assert!(!current.exists());
        fs::create_dir(&current).unwrap();
        fs::write(current.join("settings.json"), "truncated").unwrap();
        let store = Store::resolve(base, platform).unwrap();
        assert_eq!(store.support, current);
        assert!(store.writer().is_err());
        assert_eq!(
            fs::read(current.join("settings.json")).unwrap(),
            b"truncated"
        );
    }
}

#[test]
fn missing_fields_use_native_defaults_and_opaque_keys_keep_case() {
    for (platform, data) in [(Platform::Mac, MAC), (Platform::Windows, WINDOWS)] {
        let mut settings = decode_settings(platform, data).unwrap();
        assert!(
            settings.counts_tokens && settings.checks_for_updates && !settings.terminal_auto_switch
        );
        assert_eq!(settings.language, Language::En);
        settings.names.insert("Name".into(), "mixed".into());
        settings.names.insert("name".into(), "other".into());
        let encoded = encode_settings(&settings).unwrap();
        let restored = decode_settings(platform, &encoded).unwrap();
        assert_eq!(restored.names, settings.names);
        assert!(restored.login_item_set.is_none());
        settings.login_item_set = Some(false);
        let restored = decode_settings(platform, &encode_settings(&settings).unwrap()).unwrap();
        assert_eq!(restored.login_item_set, Some(false));
    }
    let raw=br#"{"Names":{},"Hidden":[],"Tray":{},"Cursor":[],"Seen":{},"Unrecognized":{"id":"a","Id":"b"}}"#;
    let settings = decode_settings(Platform::Windows, raw).unwrap();
    let value: Value = serde_json::from_slice(&encode_settings(&settings).unwrap()).unwrap();
    assert_eq!(value["Unrecognized"], json!({"id":"a","Id":"b"}));
}

#[test]
fn native_dates_preserve_fractional_seconds_and_offsets() {
    let win=br#"{"GLM:a":{"Windows":[{"Kind":"FiveHour","Used":null,"Credits":2.5,"Group":"MCP"}],"At":"2026-12-25T20:00:00.1234567+08:00"}}"#;
    let cache = decode_cache(Platform::Windows, win).unwrap();
    let reading = &cache["GLM:a"];
    assert_eq!(
        reading.at,
        Time::from_timestamp(1798200000, 123456700).unwrap()
    );
    assert_eq!(reading.windows[0].credits, Some(2.5));
    assert_eq!(reading.windows[0].kind, Kind::FiveHour);
    let mac=br#"{"workBuddy:a":{"at":819892800.1234567,"windows":[{"kind":"monthly","used":0.5}],"unknown":true}}"#;
    let cache = decode_cache(Platform::Mac, mac).unwrap();
    let value: Value =
        serde_json::from_slice(&encode_cache(Platform::Mac, &cache).unwrap()).unwrap();
    assert_eq!(value["workBuddy:a"]["at"], json!(819892800.1234567));
    assert_eq!(value["workBuddy:a"]["unknown"], true);
}

#[test]
fn cursor_billing_cleanup_is_narrow() {
    let old = br#"{"cursor:a":{"at":0,"windows":[{"kind":"weekly"},{"kind":"monthly"}]},
        "cursor:b":{"at":0,"windows":[{"kind":"monthly"},{"kind":"weekly"}]},
        "claude:c":{"at":0,"windows":[{"kind":"weekly"},{"kind":"monthly"}]}}"#;
    let cache = decode_cache(Platform::Mac, old).unwrap();
    assert_eq!(cache["cursor:a"].windows.len(), 1);
    assert_eq!(cache["cursor:b"].windows.len(), 2);
    assert_eq!(cache["claude:c"].windows.len(), 2);
}

#[test]
fn trial_json_merges_grok_only_once_and_preserves_legacy_source() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::resolve(tmp.path(), Platform::Mac).unwrap();
    fs::create_dir(&store.support).unwrap();
    let path = store.support.join("tokens.json");
    let raw=br#"{"days":{"2021-01-02":{"grok":{"new":3,"cached":1},"cursor":{"new":2,"cached":0}}},
        "files":{"42":{"offset":100,"modified":812345678.1234567,"at":812345678,"key":"abc","tokens":{"new":3,"cached":1}}}}"#;
    fs::write(&path, raw).unwrap();
    let day = "2021-01-02".parse().unwrap();
    let mut writer = store.writer().unwrap();
    assert_eq!(
        writer.history.total(day, 1, Some(Provider::Cursor)).total(),
        6
    );
    writer
        .history
        .days
        .entry(day)
        .or_default()
        .insert(Provider::Grok, Tokens { new: 2, cached: 5 });
    writer.save_history().unwrap();
    let stats = store.history().unwrap();
    assert_eq!(stats.total(day, 1, Some(Provider::Cursor)).total(), 6);
    assert_eq!(stats.total(day, 1, Some(Provider::Grok)).total(), 7);
    assert_eq!(stats.checkpoint("42").unwrap().offset, 100);
    assert_eq!(fs::read(path).unwrap(), raw);
}

#[test]
fn legacy_header_zero_counts_empty_key_and_truncation() {
    let raw=b"quotabar-tokens 1\nday\t2026-12-24\tgrok\t0\t0\nlog\t24\t0\t819892800.1234567\t\t0\t0\t\ngemini\tid\t2026-12-24\tr\t\nend\n";
    let stats = Stats::from_tsv(raw).unwrap();
    assert_eq!(stats.checkpoint("24").unwrap().key, None);
    let mut copy = vec![];
    stats.write_tsv(&mut copy).unwrap();
    assert_eq!(stats, Stats::from_tsv(&copy).unwrap());
    for end in 0..raw.len() {
        assert!(Stats::from_tsv(&raw[..end]).is_err());
    }
    assert!(Stats::from_tsv(b"quotakite-tokens 1\nunknown\nend\n").is_err());
}

#[test]
fn read_only_panel_uses_saved_language_names_visibility_and_daily_max() {
    for platform in [Platform::Mac, Platform::Windows] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::resolve(dir.path(), platform).unwrap();
        let now = Time::from_timestamp(1798200000, 0).unwrap();
        let key = format!("{}:a", Provider::Claude.id(platform));
        let hidden = format!("{}:b", Provider::Codex.id(platform));
        let day = now.with_timezone(&chrono::Local).date_naive();
        let reading = Reading::new(vec![Window::new(Kind::Weekly, Some(94.6), None)], now);
        {
            let mut writer = store.writer().unwrap();
            writer.settings.language = Language::Zh;
            writer.settings.names.insert(key.clone(), "工作".into());
            writer.settings.menu_bar.insert(key.clone(), true);
            writer.settings.hidden.insert(hidden.clone());
            writer.cache.insert(key, reading.clone());
            writer.cache.insert(hidden, reading);
            writer.history.days.entry(day).or_default().insert(
                Provider::Cursor,
                Tokens {
                    new: 10,
                    cached: 10,
                },
            );
            writer
                .history
                .official
                .insert(day, Tokens { new: 0, cached: 10 });
            writer.history.official.insert(
                day.pred_opt().unwrap(),
                Tokens {
                    new: 30,
                    cached: 10,
                },
            );
            writer.save_settings().unwrap();
            writer.save_cache().unwrap();
            writer.save_history().unwrap();
        }
        let panel = Panel::cached(&store, now, false).unwrap();
        assert_eq!(panel.rows.len(), 1);
        assert_eq!(panel.rows[0].detail, "工作   95%");
        assert_eq!(panel.labels.quit, "退出");
        assert_eq!(&panel.bars[12..], &[44, 22]);
        assert_eq!(panel.status.top, Some((Provider::Claude, 95)));
    }
}

#[test]
fn single_writer_atomic_errors_permissions_and_disabling() {
    for platform in [Platform::Mac, Platform::Windows] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::resolve(tmp.path(), platform).unwrap();
        let filename = if platform == Platform::Mac {
            "tokens.tsv"
        } else {
            "tokens.json"
        };
        let path = store.support.join(filename);
        let mut writer = store.writer().unwrap();
        assert!(store.writer().is_err());
        writer.save_history().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(&store.support).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        writer.disable_and_clear().unwrap();
        assert!(!path.exists());
        assert!(writer.save_history().is_err());
        drop(writer);
        assert!(!store.settings().unwrap().counts_tokens);
        fs::write(&path, b"broken").unwrap();
        assert_eq!(store.history().unwrap(), Stats::default());
        fs::write(
            store.support.join("settings.json"),
            encode_settings(&Settings::new(platform)).unwrap(),
        )
        .unwrap();
        assert!(store.writer().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
    }
}
