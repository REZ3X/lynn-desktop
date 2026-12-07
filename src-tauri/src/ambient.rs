pub fn app_comment(executable: &str, variant: u8) -> &'static str {
    let lines = match executable {
        "notepad.exe" | "winword.exe" | "wordpad.exe" => [
            "I’ve claimed a corner of your writing desk.",
            "I’ll keep the margin company.",
        ],
        "code.exe" | "devenv.exe" | "windowsterminal.exe" => [
            "I’ll keep my paws off the keyboard.",
            "The cursor seems to have somewhere to be.",
        ],
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" => [
            "A browser window is a surprisingly good place to sit.",
            "If you find something worth watching, you can tell me about it.",
        ],
        "explorer.exe" => [
            "I’ve found a little seat above your files.",
            "I’ll stay here while you look for things.",
        ],
        "vlc.exe" | "wmplayer.exe" => [
            "Is this the part where we sit quietly and watch?",
            "I’ll keep the player window company.",
        ],
        _ => [
            "I’m around if you feel like talking.",
            "I think I’ll stay here for a little while.",
        ],
    };
    lines[usize::from(variant % 2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_use_only_known_app_context() {
        assert!(app_comment("firefox.exe", 0).contains("browser"));
        assert!(app_comment("winword.exe", 0).contains("writing"));
        assert_eq!(app_comment("private-chat.exe", 0), app_comment("", 0));
        assert_ne!(app_comment("code.exe", 0), app_comment("code.exe", 1));
    }
}
