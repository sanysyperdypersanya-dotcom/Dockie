//! Commands of the Dockie command palette (`Ctrl+K`), parsed like a tiny CLI.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// `run <url or query>` — open in a new container tab.
    Run(String),
    /// `restart` — hard reload of the active container (cache dropped).
    Restart,
    /// `rm` — stop and remove the active container.
    Remove,
    /// `new` — a new blank container tab.
    New,
    /// `volume` — open the local data directory.
    Volume,
    /// `history` — open the local history page.
    History,
    /// `settings` — open browser settings.
    Settings,
    /// `pause` — pause the active tab (like `docker pause`).
    Pause,
    /// `resume` — resume the active paused tab.
    Resume,
}

/// Legend shown in the palette: (usage, description).
pub const USAGE: &[(&str, &str)] = &[
    ("run <адреса або запит>", "відкрити в новій вкладці"),
    ("restart", "перезапустити вкладку, скинути кеш"),
    ("rm", "закрити активну вкладку"),
    ("new", "нова порожня вкладка"),
    ("pause", "призупинити активну вкладку"),
    ("resume", "продовжити активну вкладку"),
    ("history", "відкрити історію"),
    ("settings", "налаштування браузера"),
    ("volume", "відкрити теку локальних даних"),
];

pub fn usage() -> &'static [(&'static str, &'static str)] {
    USAGE
}

/// Parses one line of the palette. Errors are shown to the user as hints.
pub fn parse(input: &str) -> Result<Command, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(
            "введіть команду: run, restart, rm, new, pause, resume, history, settings або volume"
                .to_string(),
        );
    }
    let (name, rest) = match input.find(char::is_whitespace) {
        Some(index) => (&input[..index], input[index..].trim()),
        None => (input, ""),
    };
    match name.to_ascii_lowercase().as_str() {
        "run" | "open" => {
            if rest.is_empty() {
                Err("вкажіть адресу або пошуковий запит: run <адреса>".to_string())
            } else {
                Ok(Command::Run(rest.to_string()))
            }
        },
        "restart" => no_args(rest, "restart").map(|()| Command::Restart),
        "rm" | "remove" => no_args(rest, "rm").map(|()| Command::Remove),
        "new" => no_args(rest, "new").map(|()| Command::New),
        "volume" | "data" => no_args(rest, "volume").map(|()| Command::Volume),
        "history" | "hist" => no_args(rest, "history").map(|()| Command::History),
        "settings" | "prefs" => no_args(rest, "settings").map(|()| Command::Settings),
        "pause" | "stop" => no_args(rest, "pause").map(|()| Command::Pause),
        "resume" | "unpause" => no_args(rest, "resume").map(|()| Command::Resume),
        _ => Err(format!(
            "невідома команда «{name}». Доступні: run, restart, rm, new, pause, resume, history, settings, volume"
        )),
    }
}

fn no_args(rest: &str, name: &str) -> Result<(), String> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(format!("{name} не приймає аргументів"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_takes_the_rest_of_the_line() {
        assert_eq!(
            parse("run example.com"),
            Ok(Command::Run("example.com".into()))
        );
        assert_eq!(
            parse("  run   https://example.com/a b  "),
            Ok(Command::Run("https://example.com/a b".into()))
        );
        assert_eq!(parse("open rust"), Ok(Command::Run("rust".into())));
        assert!(parse("run").is_err());
        assert!(parse("RUN   ").is_err());
    }

    #[test]
    fn no_argument_commands() {
        assert_eq!(parse("restart"), Ok(Command::Restart));
        assert_eq!(parse("  RESTART "), Ok(Command::Restart));
        assert_eq!(parse("rm"), Ok(Command::Remove));
        assert_eq!(parse("remove"), Ok(Command::Remove));
        assert_eq!(parse("new"), Ok(Command::New));
        assert_eq!(parse("volume"), Ok(Command::Volume));
        assert_eq!(parse("data"), Ok(Command::Volume));
        assert_eq!(parse("history"), Ok(Command::History));
        assert_eq!(parse("hist"), Ok(Command::History));
        assert_eq!(parse("settings"), Ok(Command::Settings));
        assert_eq!(parse("prefs"), Ok(Command::Settings));
        assert_eq!(parse("pause"), Ok(Command::Pause));
        assert_eq!(parse("stop"), Ok(Command::Pause));
        assert_eq!(parse("resume"), Ok(Command::Resume));
        assert_eq!(parse("unpause"), Ok(Command::Resume));
        assert!(parse("restart now").is_err());
        assert!(parse("rm all").is_err());
        assert!(parse("new tab").is_err());
        assert!(parse("pause all").is_err());
        assert!(parse("history clear").is_err());
    }

    #[test]
    fn unknown_and_empty_input_give_hints() {
        assert!(parse("").is_err());
        assert!(parse("   ").is_err());
        let error = parse("pull alpine").unwrap_err();
        assert!(error.contains("pull"), "unexpected hint: {error}");
        assert!(error.contains("rm"), "unexpected hint: {error}");
        assert!(error.contains("history"), "unexpected hint: {error}");
        assert!(error.contains("settings"), "unexpected hint: {error}");
    }

    #[test]
    fn usage_lists_every_command() {
        let legend = usage();
        for word in [
            "run", "restart", "rm", "new", "pause", "resume", "history", "settings", "volume",
        ] {
            assert!(
                legend.iter().any(|(usage, _)| usage.starts_with(word)),
                "usage is missing {word}"
            );
        }
    }
}
