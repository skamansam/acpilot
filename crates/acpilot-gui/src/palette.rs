//! The command palette's entries, and the matching that makes it worth opening.
//!
//! This is deliberately data plus one pure function. The shell turns the result
//! into rows; nothing here knows about gpui, so the matching is tested without a
//! window and can be reused by the TUI's palette when the editor phase (P6) gets one.

use crate::profiles::ShellProfile;

/// What an entry does when it is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandId {
    /// Make this profile the current one.
    SelectProfile(usize),
    /// Show the About panel.
    ///
    /// It is in the palette because the native menu that carries it is drawn on
    /// macOS only; without this row, About has no way to open on Linux or
    /// Windows, where gpui 0.2.2 draws no menu bar at all.
    About,
    /// Swap the stats bar's figures for the source behind each one.
    ///
    /// The bar has no room for provenance, and provenance is the difference
    /// between a number someone measured and a number this client guessed, so it
    /// is one row away rather than absent.
    StatsSources,
    /// Read the repository: changed paths, their diff, and the commit composer.
    SourceControl,
    /// Ask the daemon to test the worst stalled host again.
    RetryHost,
    /// Keep the window open for editing while a host is away.
    KeepEditingOffline,
    /// Show the daemon's newest log lines.
    InspectLogs,
    /// Leave the app.
    Quit,
}

/// One palette entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// What choosing it does.
    pub id: CommandId,
    /// The line the user reads.
    pub label: String,
    /// The line under it, so two profiles with similar names are distinguishable.
    pub detail: String,
}

/// The entries for a window opened on these profiles.
#[must_use]
pub fn commands(profiles: &[ShellProfile]) -> Vec<Command> {
    let mut commands: Vec<Command> = profiles
        .iter()
        .enumerate()
        .map(|(index, profile)| Command {
            id: CommandId::SelectProfile(index),
            label: format!("Switch to {}", profile.name()),
            detail: format!("{} · {}", profile.root().display(), profile.summary()),
        })
        .collect();
    commands.push(Command {
        id: CommandId::About,
        label: "About Acpilot".to_owned(),
        detail: format!("Version {}", acpilot_core::VERSION),
    });
    commands.push(Command {
        id: CommandId::StatsSources,
        label: "Where the stats came from".to_owned(),
        detail: "Each figure's source, instead of its numbers".to_owned(),
    });
    commands.push(Command {
        id: CommandId::SourceControl,
        label: "Source control".to_owned(),
        detail: "Changed files, their diff, and a confirmed commit".to_owned(),
    });
    commands.push(Command {
        id: CommandId::RetryHost,
        label: "Retry host".to_owned(),
        detail: "Ask the daemon to test the stalled host again".to_owned(),
    });
    commands.push(Command {
        id: CommandId::KeepEditingOffline,
        label: "Keep editing offline".to_owned(),
        detail: "Keep panes open; a save waits in the daemon outbox".to_owned(),
    });
    commands.push(Command {
        id: CommandId::InspectLogs,
        label: "Inspect logs".to_owned(),
        detail: "The newest lines of the daemon's log".to_owned(),
    });
    commands.push(Command {
        id: CommandId::Quit,
        label: "Quit Acpilot".to_owned(),
        detail: "Close the window".to_owned(),
    });
    commands
}

/// The indices of the commands a query matches, best effort but predictable.
///
/// Every whitespace-separated term must appear somewhere in the label or the
/// detail, case-insensitively. That is deliberately dumber than a fuzzy score:
/// with five or six entries, a ranking nobody can explain is worse than a filter
/// that either shows an entry or does not.
#[must_use]
pub fn filter(commands: &[Command], query: &str) -> Vec<usize> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return (0..commands.len()).collect();
    }
    commands
        .iter()
        .enumerate()
        .filter(|(_, command)| {
            let haystack = format!("{} {}", command.label, command.detail).to_lowercase();
            terms.iter().all(|term| haystack.contains(term.as_str()))
        })
        .map(|(index, _)| index)
        .collect()
}

/// Move a selection by `delta`, wrapping at both ends.
///
/// An empty list stays at 0 rather than panicking on a modulo of zero, which is
/// the state a query with no matches puts the palette in.
#[must_use]
pub fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as isize;
    let moved = (current as isize + delta) % len;
    moved.rem_euclid(len) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real profile directory, because `ShellProfile` only exists for one that
    /// opens: the window never invents a profile, so neither does the test.
    fn profile(name: &str, rules: usize, agents: bool) -> (tempfile::TempDir, ShellProfile) {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join(name);
        std::fs::create_dir(&root).expect("profile directory");
        let mut config = String::from("schema_version = 1\n\n[policy]\n");
        for index in 0..rules {
            config.push_str(&format!(
                "\n[[policy.rules]]\nid = \"rule-{index}\"\ndecision = \"allow\"\ntool = \"execute\"\n"
            ));
        }
        std::fs::write(root.join("config.toml"), config).expect("write config");
        if agents {
            std::fs::write(root.join("agents.toml"), "schema_version = 1\n").expect("write agents");
        }
        let profile = ShellProfile::open(&root).expect("the profile opens");
        (dir, profile)
    }

    /// The commands plus the directories that keep their profiles real.
    fn list() -> (Vec<tempfile::TempDir>, Vec<Command>) {
        let (first, work) = profile("work", 2, true);
        let (second, personal) = profile("personal", 0, false);
        (vec![first, second], commands(&[work, personal]))
    }

    #[test]
    fn there_is_one_entry_per_profile_one_for_about_one_for_the_stats_and_one_to_leave() {
        let (_dirs, commands) = list();
        assert_eq!(commands.len(), 9);
        assert_eq!(commands[0].label, "Switch to work");
        assert_eq!(commands[0].id, CommandId::SelectProfile(0));
        assert!(
            commands[0].detail.contains("2 rules"),
            "{}",
            commands[0].detail
        );
        assert!(commands[0].detail.contains("own agents"));
        assert_eq!(commands[1].id, CommandId::SelectProfile(1));
        assert!(commands[1].detail.contains("shipped policy"));
        assert_eq!(commands[2].id, CommandId::About);
        assert_eq!(commands[3].id, CommandId::StatsSources);
        assert_eq!(commands[4].id, CommandId::SourceControl);
        assert_eq!(commands[5].id, CommandId::RetryHost);
        assert_eq!(commands[6].id, CommandId::KeepEditingOffline);
        assert_eq!(commands[7].id, CommandId::InspectLogs);
        assert_eq!(commands[8].id, CommandId::Quit);
    }

    #[test]
    fn about_is_reachable_without_a_menu_bar() {
        // The native menu is drawn on macOS only, so the palette row is the only
        // way to open About on Linux and Windows. Its detail carries the version
        // the same constant names, so a wrong build number is visible here too.
        let (_dirs, commands) = list();
        let about = commands
            .iter()
            .find(|command| command.id == CommandId::About)
            .expect("the palette offers About");
        assert!(
            about.detail.contains(acpilot_core::VERSION),
            "{}",
            about.detail
        );
        assert!(!filter(&commands, "about").is_empty());
    }

    #[test]
    fn an_empty_query_shows_everything_in_order() {
        let (_dirs, commands) = list();
        assert_eq!(filter(&commands, ""), (0..9).collect::<Vec<_>>());
        assert_eq!(filter(&commands, "   "), (0..9).collect::<Vec<_>>());
    }

    #[test]
    fn a_query_narrows_by_name_case_insensitively() {
        let (_dirs, commands) = list();
        assert_eq!(filter(&commands, "work"), vec![0]);
        assert_eq!(filter(&commands, "WORK"), vec![0]);
        assert_eq!(filter(&commands, "quit"), vec![8]);
    }

    #[test]
    fn every_whitespace_term_has_to_match() {
        let (_dirs, commands) = list();
        assert_eq!(filter(&commands, "switch personal"), vec![1]);
        assert_eq!(filter(&commands, "switch nothing"), Vec::<usize>::new());
    }

    #[test]
    fn the_detail_is_searchable_too() {
        let (_dirs, commands) = list();
        // "shipped" is only in the detail of the profile with no rules.
        assert_eq!(filter(&commands, "shipped"), vec![1]);
    }

    #[test]
    fn a_query_that_matches_nothing_selects_nothing_rather_than_panicking() {
        let (_dirs, commands) = list();
        let matched = filter(&commands, "zzz");
        assert!(matched.is_empty());
        assert_eq!(move_selection(3, matched.len(), 1), 0);
        assert_eq!(move_selection(3, matched.len(), -1), 0);
    }

    #[test]
    fn selection_wraps_at_both_ends() {
        assert_eq!(move_selection(0, 3, 1), 1);
        assert_eq!(move_selection(2, 3, 1), 0);
        assert_eq!(move_selection(0, 3, -1), 2);
        assert_eq!(move_selection(0, 1, 1), 0);
        assert_eq!(move_selection(1, 3, 3), 1);
    }

    #[test]
    fn the_quit_entry_is_last_so_it_never_shadows_a_profile() {
        let (_dirs, commands) = list();
        assert_eq!(
            commands.last().map(|command| command.id),
            Some(CommandId::Quit)
        );
    }

    #[test]
    fn the_detail_names_the_path_so_two_similar_profiles_are_distinguishable() {
        let (_dirs, commands) = list();
        assert!(
            commands[0].detail.contains("work"),
            "the detail says which directory: {}",
            commands[0].detail
        );
    }
}
