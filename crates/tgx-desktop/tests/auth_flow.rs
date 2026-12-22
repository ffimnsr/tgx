use std::path::Path;

use tempfile::TempDir;
use tgx_core::api::{ApiError, AuthState, Command, Event, RequestId};
use tgx_core::config::{load_config, write_config, AppConfig};
use tgx_core::model::AccountId;
use tgx_core::session::SessionOptions;
use tgx_desktop::{App, AuthScreen, KeyAction, MessageKey, Screen, CODE_LENGTH};
use tgx_runtime::backend::{PasswordOutcome, SignInOutcome};
use tgx_runtime::{spawn_runtime, FakeBackend, RuntimeConfig};
use tgx_store::accounts::AccountRecord;
use tgx_store::actor::{spawn_store_actor, StoreHandle};

fn test_config() -> AppConfig {
    AppConfig {
        telegram_api_id: 12345,
        telegram_api_hash: "0123456789abcdef0123456789abcdef".to_string(),
    }
}

fn write_config_file(path: &Path) {
    write_config(path, &test_config()).unwrap();
}

fn account(id: i64, phone: Option<&str>, active: bool) -> AccountRecord {
    AccountRecord {
        account_id: id,
        label: format!("Account {id}"),
        phone: phone.map(str::to_string),
        user_id: None,
        is_active: active,
        sort_order: id,
    }
}

async fn store_with_account(dir: &TempDir, record: AccountRecord) -> StoreHandle {
    let store = spawn_store_actor(dir.path().join("store.db"), 8).unwrap();
    store.add_account(record).await.unwrap();
    store
}

async fn pump_until(app: &mut App, predicate: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        if predicate(app) {
            return;
        }
        let runtime = app.runtime.clone().expect("runtime attached");
        if let Ok(Some(event)) = runtime.try_recv_event().await {
            let commands = app.handle_event(event).await;
            for command in commands {
                let _ = app.send_command(command).await;
            }
        } else {
            tokio::task::yield_now().await;
        }
    }
    panic!(
        "condition not reached; screen={:?} auth_screen={:?} error={:?}",
        app.screen, app.auth.screen, app.auth.error
    );
}

#[test]
fn boot_transitions_and_config_setup() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");

    let mut app = App::new_booting(config_path.clone());
    assert_eq!(app.screen, Screen::Boot);
    assert_eq!(app.view_model().subtitle, Some(MessageKey::BootLoading));

    app.complete_boot(Vec::new(), false);
    assert_eq!(app.screen, Screen::Config);
    assert_eq!(app.config_form.error, Some(MessageKey::ConfigMissing));
    assert_eq!(app.view_model().title, MessageKey::ConfigTitle);

    assert_eq!(
        app.save_config("0", &test_config().telegram_api_hash),
        Err(MessageKey::ConfigInvalidApiId)
    );
    assert_eq!(app.screen, Screen::Config);
    assert_eq!(app.view_model().error, Some(MessageKey::ConfigInvalidApiId));
    assert!(!config_path.exists());

    app.save_config("12345", &test_config().telegram_api_hash)
        .unwrap();
    assert_eq!(app.screen, Screen::Intro);
    assert_eq!(load_config(&config_path).unwrap().unwrap(), test_config());
    assert_eq!(
        app.view_model().primary_action,
        Some(MessageKey::IntroPhone)
    );

    let auto = App::boot(
        config_path.clone(),
        vec![account(1, Some("+15551234567"), true)],
        true,
    );
    assert_eq!(auto.screen, Screen::Main);
    assert_eq!(auto.active_account, Some(AccountId("1".to_string())));
    assert_eq!(
        auto.view_model().account_label.as_deref(),
        Some("Account 1")
    );

    let intro = App::boot(
        config_path,
        vec![account(1, Some("+15551234567"), true)],
        false,
    );
    assert_eq!(intro.screen, Screen::Intro);
}

#[test]
fn intro_phone_validation_and_existing_account_switch() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(
        config_path.clone(),
        vec![account(42, Some("+15551234567"), false)],
        false,
    );
    assert_eq!(app.screen, Screen::Intro);

    app.set_quick_settings("en", "dark");
    assert_eq!(app.intro.language, "en");
    assert_eq!(app.intro.theme, "dark");
    assert!(app.quick_settings_path.exists());
    let reloaded = App::boot(config_path.clone(), Vec::new(), false);
    assert_eq!(reloaded.intro.language, "en");
    assert_eq!(reloaded.intro.theme, "dark");

    app.start_phone();
    assert_eq!(app.screen, Screen::Auth);
    app.set_phone_input("abc");
    assert_eq!(app.submit_phone(), Err(MessageKey::PhoneInvalid));
    assert_eq!(app.view_model().error, Some(MessageKey::PhoneInvalid));

    app.set_phone_input("(555) 123-4567");
    assert_eq!(app.auth.existing_account, Some(42));
    assert_eq!(app.view_model().existing_account, Some(42));
    assert_eq!(
        app.submit_phone().unwrap(),
        Command::RequestLoginCode {
            phone: "+15551234567".to_string()
        }
    );
    let switch = app.switch_to_existing_account().unwrap();
    assert_eq!(
        switch,
        Command::StartAccount {
            account_id: AccountId("42".to_string())
        }
    );
    assert_eq!(app.screen, Screen::Main);
    assert_eq!(app.active_account, Some(AccountId("42".to_string())));
}

#[tokio::test]
async fn code_screen_auto_submit_paste_errors_and_success() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path, Vec::new(), false);
    let store = store_with_account(&dir, account(1, None, false)).await;
    app.attach_store(store.clone());
    app.start_phone();
    app.auth.on_code_sent("+15551234567".to_string());
    assert_eq!(app.auth.screen, AuthScreen::Code);
    let code_view = app.view_model();
    assert_eq!(code_view.subtitle, Some(MessageKey::CodeSentTo));
    assert!(code_view
        .error_args
        .contains(&("phone".to_string(), "+15551234567".to_string())));
    assert!(app.auth.resend_available && app.auth.call_available);

    let command = app.handle_key(KeyAction::Character('1')).unwrap();
    assert!(command.is_none());
    for ch in ['2', '3', '4'] {
        assert!(app.handle_key(KeyAction::Character(ch)).unwrap().is_none());
    }
    let auto = app.handle_key(KeyAction::Character('5')).unwrap().unwrap();
    assert_eq!(
        auto,
        Command::SubmitLoginCode {
            code: "12345".to_string()
        }
    );
    assert_eq!(app.auth.code.len(), CODE_LENGTH);

    app.auth.code.clear();
    let pasted = app
        .handle_key(KeyAction::PasteCode(" 12-345 ".into()))
        .unwrap();
    assert_eq!(
        pasted,
        Some(Command::SubmitLoginCode {
            code: "12345".to_string()
        })
    );

    let failed = app
        .handle_event(Event::AuthFailed {
            request_id: RequestId(1),
            error: ApiError::Auth("phone_code_invalid".to_string()),
        })
        .await;
    assert!(failed.is_empty());
    assert_eq!(app.auth.error, Some(MessageKey::CodeInvalid));
    assert!(app.auth.code.is_empty());

    app.handle_event(Event::AuthFailed {
        request_id: RequestId(2),
        error: ApiError::Auth("phone_code_expired".to_string()),
    })
    .await;
    assert_eq!(app.auth.error, Some(MessageKey::CodeExpired));

    app.handle_event(Event::FloodWaitStarted {
        request_id: RequestId(3),
        seconds: 3,
    })
    .await;
    assert_eq!(app.auth.error, Some(MessageKey::CodeFloodWait));
    assert_eq!(app.auth.flood_seconds, Some(3));
    app.auth.tick_flood();
    assert_eq!(app.auth.flood_seconds, Some(2));

    let commands = app
        .handle_event(Event::LoginCompleted {
            request_id: RequestId(4),
            account_id: AccountId("1".to_string()),
        })
        .await;
    assert_eq!(commands, vec![Command::LoadSelf]);
    assert_eq!(app.screen, Screen::Main);
    assert!(app.auth.code.is_empty());
    let accounts = store.list_accounts().await.unwrap();
    assert_eq!(accounts.len(), 1);
    assert!(accounts[0].is_active);
    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn password_screen_hint_masked_wrong_retry_flood() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.start_phone();
    app.auth.on_password_required(Some("pet-name".to_string()));
    assert_eq!(app.auth.screen, AuthScreen::Password);
    let view = app.view_model();
    assert!(view.password_masked);
    assert_eq!(view.subtitle, Some(MessageKey::PasswordHint));
    assert!(view
        .error_args
        .contains(&("hint".to_string(), "pet-name".to_string())));
    assert_eq!(app.auth.hint.as_deref(), Some("pet-name"));

    let mut no_hint = App::boot(config_path, Vec::new(), false);
    no_hint.start_phone();
    no_hint.auth.on_password_required(None);
    assert_eq!(no_hint.view_model().subtitle, None);

    app.auth.password = "wrong".to_string();
    let command = app.submit_password().unwrap();
    assert_eq!(
        command,
        Command::CheckPassword {
            password: "wrong".to_string()
        }
    );
    assert!(app.auth.password.is_empty());

    app.handle_event(Event::AuthFailed {
        request_id: RequestId(1),
        error: ApiError::Auth("password_hash_invalid".to_string()),
    })
    .await;
    assert_eq!(app.auth.error, Some(MessageKey::PasswordWrong));

    app.handle_event(Event::FloodWaitStarted {
        request_id: RequestId(2),
        seconds: 4,
    })
    .await;
    assert_eq!(app.auth.error, Some(MessageKey::CodeFloodWait));
    assert_eq!(app.auth.flood_seconds, Some(4));

    app.auth.password = "correct".to_string();
    let retry = app.submit_password().unwrap();
    assert_eq!(
        retry,
        Command::CheckPassword {
            password: "correct".to_string()
        }
    );
    app.handle_event(Event::LoginCompleted {
        request_id: RequestId(3),
        account_id: AccountId("2".to_string()),
    })
    .await;
    assert_eq!(app.screen, Screen::Main);
}

#[tokio::test]
async fn qr_login_and_email_verification_flows() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);

    let fake = FakeBackend::new("1");
    fake.push_qr(Ok(tgx_runtime::QrLoginOutcome::Token {
        url: "tg://login?token=AQIDBAUG".to_string(),
        expires_unix: 1000,
    }));
    fake.push_qr(Ok(tgx_runtime::QrLoginOutcome::Authorized {
        account_id: AccountId("42".to_string()),
    }));
    let runtime = spawn_runtime(
        fake.clone(),
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    );
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(runtime.clone());

    let cmd = app.start_qr();
    assert_eq!(cmd, Command::RequestQrLogin);
    assert_eq!(app.screen, Screen::Auth);
    assert_eq!(app.auth.screen, AuthScreen::Qr);
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.auth.qr_url.is_some()).await;
    assert!(app
        .auth
        .qr_url
        .as_deref()
        .unwrap()
        .starts_with("tg://login?token="));
    assert!(tgx_desktop::qr::encode_qr_svg(app.auth.qr_url.as_deref().unwrap()).is_some());

    // Expiry triggers refresh action.
    assert_eq!(
        app.auth.tick_qr(1001),
        tgx_desktop::auth::QrTickAction::RefreshExpired
    );

    // Polling succeeds and logs in.
    app.send_command(Command::PollQrLogin).await.unwrap();
    pump_until(&mut app, |app| app.screen == Screen::Main).await;
    assert_eq!(app.active_account, Some(AccountId("42".to_string())));

    // QR login with 2FA password handoff.
    let fake_password = FakeBackend::new("3");
    fake_password.push_qr(Ok(tgx_runtime::QrLoginOutcome::PasswordRequired {
        hint: Some("pet-name".to_string()),
    }));
    fake_password.push_password(Ok(tgx_runtime::backend::PasswordOutcome::Authorized {
        account_id: AccountId("43".to_string()),
    }));
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake_password,
        None,
        RuntimeConfig::new(AccountId("3".to_string())),
    ));
    let cmd = app.start_qr();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Password).await;
    let view = app.view_model();
    assert_eq!(view.subtitle, Some(MessageKey::PasswordHint));
    assert!(view
        .error_args
        .contains(&("hint".to_string(), "pet-name".to_string())));
    app.auth.password = "correct".to_string();
    let cmd = app.submit_password().unwrap();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.screen == Screen::Main).await;
    assert_eq!(app.active_account, Some(AccountId("43".to_string())));

    // Required-email verification flow.
    let fake_email = FakeBackend::new("2");
    fake_email.push_login_code(Ok(()));
    fake_email.push_sign_in(Ok(SignInOutcome::EmailRequired {
        email_pattern: Some("u***@example.com".to_string()),
    }));
    fake_email.push_email_code(Ok(tgx_runtime::EmailCodeInfo {
        email_pattern: "user@example.com".to_string(),
        length: 6,
    }));
    fake_email.push_email_verify(Ok("user@example.com".to_string()));
    let email_rt = spawn_runtime(
        fake_email,
        None,
        RuntimeConfig::new(AccountId("2".to_string())),
    );
    let mut app = App::boot(config_path, Vec::new(), false);
    app.attach_runtime(email_rt);
    app.start_phone();
    assert!(app.auth.email_available());
    app.set_phone_input("5551234567");
    let cmd = app.submit_phone().unwrap();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Code).await;
    app.auth.code = "12345".to_string();
    let cmd = app.submit_code().unwrap();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Email).await;
    app.auth.set_email_input("user@example.com");
    let cmd = app.submit_email().unwrap();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| app.auth.email_code_sent).await;
    app.auth.set_email_code("123456");
    let cmd = app.submit_email().unwrap();
    app.send_command(cmd).await.unwrap();
    pump_until(&mut app, |app| {
        app.auth.email_verified.as_deref() == Some("user@example.com")
    })
    .await;

    // Sign-up still reports unsupported cleanly.
    app.auth.start_signup();
    assert_eq!(app.auth.screen, AuthScreen::Signup);
    assert_eq!(app.submit_signup(), Err(MessageKey::SignupUnsupported));
    app.auth.signup_first = "Ada".to_string();
    app.auth.signup_last = "Lovelace".to_string();
    let command = app.submit_signup().unwrap();
    assert_eq!(
        command,
        Command::SignUp {
            first_name: "Ada".to_string(),
            last_name: "Lovelace".to_string()
        }
    );

    app.handle_event(Event::AuthFailed {
        request_id: RequestId(1),
        error: ApiError::unsupported("sign-up requires an official Telegram client"),
    })
    .await;
    assert!(app.auth.signup_unsupported);
    assert_eq!(app.auth.error, Some(MessageKey::SignupUnsupported));
    let view = app.view_model();
    assert!(view.signup_unsupported);
    assert_eq!(view.title, MessageKey::SignupTitle);

    let back = app.go_back();
    assert!(back.is_none());
    assert_eq!(app.auth.screen, AuthScreen::Phone);
}

#[test]
fn qr_back_returns_to_intro_and_cancels_pending_request() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path, Vec::new(), false);
    assert_eq!(app.screen, Screen::Intro);

    assert_eq!(app.start_qr(), Command::RequestQrLogin);
    assert_eq!(app.screen, Screen::Auth);
    assert_eq!(app.auth.screen, AuthScreen::Qr);
    app.auth.begin_request(RequestId(21));
    assert_eq!(app.go_back(), Some(Command::CancelAuth));
    assert_eq!(app.screen, Screen::Intro);
    assert_eq!(app.auth.screen, AuthScreen::Phone);
    assert!(!app.auth.busy);
    assert_eq!(app.auth.request_id, None);

    let _ = app.start_qr();
    app.auth
        .on_qr_token("tg://login?token=AQID".to_string(), 1000, 900);
    assert_eq!(app.auth.start_qr(), Command::RequestQrLogin);
    app.auth
        .on_qr_token("tg://login?token=AQID".to_string(), 1000, 900);
    assert_eq!(app.go_back(), None);
    assert_eq!(app.screen, Screen::Intro);
}

#[test]
fn back_and_cancel_clears_busy_and_tokens() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path, Vec::new(), false);
    app.start_phone();
    app.set_phone_input("5551234567");
    app.submit_phone().unwrap();
    app.auth.begin_request(RequestId(7));
    app.auth.on_code_sent("+15551234567".to_string());
    app.auth.push_code_char('1');
    app.auth.begin_request(RequestId(8));

    let cancel = app.go_back();
    assert_eq!(cancel, Some(Command::CancelAuth));
    assert!(!app.auth.busy);
    assert_eq!(app.auth.request_id, None);
    assert!(app.auth.code.is_empty());
    assert_eq!(app.auth.screen, AuthScreen::Phone);

    assert_eq!(app.go_back(), None);
    assert_eq!(app.screen, Screen::Intro);
    assert_eq!(app.go_back(), None);
    assert_eq!(app.screen, Screen::Intro);
    assert!(!app.auth.busy);
    assert_eq!(app.auth.request_id, None);
}

#[tokio::test]
async fn session_revoked_returns_to_auth_without_deleting_data() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let record = account(5, Some("+15551234567"), true);
    let store = store_with_account(&dir, record.clone()).await;
    let mut app = App::boot(config_path, vec![record], true);
    app.attach_store(store.clone());
    assert_eq!(app.screen, Screen::Main);

    app.handle_event(Event::SessionRevoked {
        error: ApiError::Auth("SESSION_REVOKED".to_string()),
    })
    .await;
    assert_eq!(app.screen, Screen::Auth);
    assert!(app.session_revoked_notice);
    assert_eq!(app.auth.error, Some(MessageKey::SessionRevoked));
    assert_eq!(app.auth.screen, AuthScreen::Phone);
    assert_eq!(store.list_accounts().await.unwrap().len(), 1);

    app.handle_event(Event::AuthStateChanged {
        request_id: RequestId(99),
        state: AuthState::Authorized,
    })
    .await;
    assert_eq!(app.screen, Screen::Auth);
    store.shutdown().await.unwrap();
}

#[tokio::test]
async fn logout_confirmation_cancel_is_safe_and_confirm_clears_selected_data() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let session_path = dir.path().join("session");
    std::fs::write(&session_path, b"session-data").unwrap();
    let record = account(9, Some("+15551234567"), true);
    let store = store_with_account(&dir, record.clone()).await;
    let backend =
        FakeBackend::with_session_lock("9", &session_path, SessionOptions::default()).unwrap();
    let runtime = spawn_runtime(
        backend.clone(),
        Some(store.clone()),
        RuntimeConfig::new(AccountId("9".to_string())),
    );
    let mut app = App::boot(config_path, vec![record], true);
    app.attach_store(store.clone());
    app.attach_runtime(runtime);
    app.set_session_path(session_path.clone());
    assert_eq!(app.screen, Screen::Main);

    app.request_logout();
    assert!(app.logout.visible);
    app.cancel_logout();
    assert!(!app.logout.visible);
    assert!(session_path.exists());
    assert_eq!(store.list_accounts().await.unwrap().len(), 1);
    assert!(backend.lock_held());

    app.request_logout();
    app.toggle_clear_local_data();
    assert!(app.logout.clear_local_data);
    app.confirm_logout(true).await.unwrap();
    assert!(!session_path.exists());
    assert!(!backend.lock_held());
    assert!(app.runtime.is_none());
    assert!(app.accounts.is_empty());
    assert_eq!(app.active_account, None);
    assert_eq!(app.screen, Screen::Intro);
    assert_eq!(app.view_model().screen, Screen::Intro);
    // Store actor was shut down by runtime shutdown after the account removal.
    assert!(store.list_accounts().await.is_err());
}

#[tokio::test]
async fn keyboard_accessibility_and_view_keys_across_auth_screens() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let mut app = App::boot(config_path, Vec::new(), false);
    app.start_phone();
    assert!(app.accessibility_checklist().passed());
    let phone_view = app.view_model();
    assert!(!phone_view.labels.is_empty());
    assert!(!phone_view.focus_order.is_empty());
    assert!(phone_view
        .focus_order
        .iter()
        .all(|target| !target.label_key().id().is_empty()));

    app.set_phone_input("5551234567");
    let submit = app.handle_key(KeyAction::Submit).unwrap().unwrap();
    assert!(matches!(submit, Command::RequestLoginCode { .. }));

    app.auth.on_code_sent("+15551234567".to_string());
    let code_view = app.view_model();
    assert!(code_view.labels.contains(&MessageKey::CodeLabel));
    assert!(code_view
        .focus_order
        .iter()
        .any(|target| target.label_key() == MessageKey::CodeLabel));
    let pasted = app
        .handle_key(KeyAction::PasteCode(" 12-345 ".into()))
        .unwrap();
    assert!(matches!(pasted, Some(Command::SubmitLoginCode { .. })));
    app.handle_key(KeyAction::Backspace).unwrap();
    assert_eq!(app.auth.code.len(), CODE_LENGTH - 1);
    assert!(app.accessibility_checklist().passed());

    app.auth.on_password_required(Some("hint".to_string()));
    let password_view = app.view_model();
    assert!(password_view.password_masked);
    assert!(password_view.labels.contains(&MessageKey::PasswordLabel));
    assert!(app.accessibility_checklist().passed());

    app.auth.start_signup();
    let signup_view = app.view_model();
    assert!(signup_view.labels.contains(&MessageKey::SignupFirstName));
    assert!(app.accessibility_checklist().passed());

    let back = app.handle_key(KeyAction::Back).unwrap();
    assert!(back.is_none());
    assert_eq!(app.auth.screen, AuthScreen::Password);
    app.handle_key(KeyAction::Back).unwrap();
    assert_eq!(app.auth.screen, AuthScreen::Code);
    app.handle_key(KeyAction::Back).unwrap();
    assert_eq!(app.auth.screen, AuthScreen::Phone);
}

#[tokio::test]
async fn fake_runtime_auth_happy_path_and_2fa() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);
    let fake = FakeBackend::new("1");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::Authorized {
        account_id: AccountId("7".to_string()),
    }));
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    ));
    app.start_phone();
    app.set_phone_input("5551234567");
    let command = app.submit_phone().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Code).await;
    let command = app
        .handle_key(KeyAction::PasteCode("12345".into()))
        .unwrap()
        .unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.screen == Screen::Main).await;
    assert_eq!(app.active_account, Some(AccountId("7".to_string())));

    // Cancel in-flight auth through the runtime command boundary.
    let cancel_fake = FakeBackend::new("3");
    let mut cancel_app = App::boot(config_path.clone(), Vec::new(), false);
    cancel_app.attach_runtime(spawn_runtime(
        cancel_fake.clone(),
        None,
        RuntimeConfig::new(AccountId("3".to_string())),
    ));
    cancel_app.start_phone();
    cancel_app.auth.begin_request(RequestId(55));
    let cancel = cancel_app.go_back().unwrap();
    assert_eq!(cancel, Command::CancelAuth);
    cancel_app.send_command(cancel).await.unwrap();
    for _ in 0..100 {
        if cancel_fake
            .calls()
            .iter()
            .any(|call| matches!(call, tgx_runtime::FakeCall::CancelAuth))
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(cancel_fake
        .calls()
        .iter()
        .any(|call| matches!(call, tgx_runtime::FakeCall::CancelAuth)));
    assert!(!cancel_app.auth.busy);

    let fake = FakeBackend::new("2");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::PasswordRequired {
        hint: Some("pet".to_string()),
    }));
    fake.push_password(Ok(PasswordOutcome::Authorized {
        account_id: AccountId("8".to_string()),
    }));
    let mut app = App::boot(config_path, Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("2".to_string())),
    ));
    app.start_phone();
    app.set_phone_input("5551234567");
    let command = app.submit_phone().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Code).await;
    let command = app
        .handle_key(KeyAction::PasteCode("12345".into()))
        .unwrap()
        .unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Password).await;
    app.auth.password = "secret".to_string();
    let command = app.submit_password().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.screen == Screen::Main).await;
    assert!(app.auth.password.is_empty());
    assert_eq!(app.active_account, Some(AccountId("8".to_string())));
}

#[tokio::test]
async fn fake_runtime_wrong_code_retry_flood_offline_and_signup() {
    let dir = TempDir::new().unwrap();
    let config_path = dir.path().join("config.toml");
    write_config_file(&config_path);

    // Wrong code then retry succeeds.
    let fake = FakeBackend::new("1");
    fake.push_login_code(Ok(()));
    fake.push_sign_in(Ok(SignInOutcome::InvalidCode));
    fake.push_sign_in(Ok(SignInOutcome::Authorized {
        account_id: AccountId("9".to_string()),
    }));
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    ));
    app.start_phone();
    app.set_phone_input("5551234567");
    let command = app.submit_phone().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.screen == AuthScreen::Code).await;
    let command = app
        .handle_key(KeyAction::PasteCode("12345".into()))
        .unwrap()
        .unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| {
        app.auth.error == Some(MessageKey::CodeInvalid)
    })
    .await;
    assert!(app.auth.code.is_empty());
    let command = app
        .handle_key(KeyAction::PasteCode("12345".into()))
        .unwrap()
        .unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.screen == Screen::Main).await;

    // Flood wait.
    let fake = FakeBackend::new("1");
    fake.push_login_code(Err(ApiError::Network("FLOOD_WAIT_17".to_string())));
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    ));
    app.start_phone();
    app.set_phone_input("5551234567");
    let command = app.submit_phone().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.flood_seconds == Some(17)).await;
    assert_eq!(app.auth.error, Some(MessageKey::CodeFloodWait));
    app.auth.tick_flood();
    assert_eq!(app.auth.flood_seconds, Some(16));

    // Offline.
    let fake = FakeBackend::new("1");
    fake.push_login_code(Err(ApiError::Network("offline".to_string())));
    let mut app = App::boot(config_path.clone(), Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    ));
    app.start_phone();
    app.set_phone_input("5551234567");
    let command = app.submit_phone().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.error == Some(MessageKey::Offline)).await;

    // Sign-up unsupported through the fake runtime.
    let fake = FakeBackend::new("1");
    let mut app = App::boot(config_path, Vec::new(), false);
    app.attach_runtime(spawn_runtime(
        fake,
        None,
        RuntimeConfig::new(AccountId("1".to_string())),
    ));
    app.start_phone();
    app.auth.start_signup();
    app.auth.signup_first = "Ada".to_string();
    app.auth.signup_last = "Lovelace".to_string();
    let command = app.submit_signup().unwrap();
    app.send_command(command).await.unwrap();
    pump_until(&mut app, |app| app.auth.signup_unsupported).await;
    assert_eq!(app.auth.error, Some(MessageKey::SignupUnsupported));
}
