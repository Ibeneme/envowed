use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

struct Project(PathBuf);

impl Project {
    fn new(files: &[(&str, &str)]) -> Project {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("envowed-{}-{number}", std::process::id()));
        for (name, text) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Project(root)
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        let output =
            Command::new(env!("CARGO_BIN_EXE_envowed")).current_dir(&self.0).args(args).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        (output.status.code().unwrap(), text.into_owned())
    }

    fn git(&self, args: &[&str]) {
        assert!(Command::new("git").arg("-C").arg(&self.0).args(args).status().unwrap().success());
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reports_undocumented_variables_with_their_place() {
    let project = Project::new(&[
        (".env.example", "PORT=3000\n"),
        ("src/app.ts", "listen(process.env.PORT);\nconnect(process.env.DB_URL);\n"),
        ("node_modules/x/index.js", "process.env.NOT_MINE"),
    ]);
    let (code, text) = project.run(&[]);
    assert_eq!(code, 1);
    assert!(text.contains("DB_URL") && text.contains("app.ts:2"), "{text}");
    assert!(!text.contains("NOT_MINE") && !text.contains("PORT"), "{text}");
    assert_eq!(project.run(&["--ignore", "DB_URL"]).0, 0);
}

#[test]
fn values_are_never_printed() {
    let project = Project::new(&[
        (".env.example", "OLD=exampleSECRET\nB=\n"),
        (".env", "API_KEY=superSECRET\n"),
        ("a.js", "process.env.API_KEY"),
    ]);
    let (code, text) = project.run(&[]);
    assert_eq!(code, 1);
    assert!(text.contains("API_KEY") && !text.contains("SECRET"), "{text}");
}

#[test]
fn write_adds_names_without_values_and_keeps_the_rest() {
    let project = Project::new(&[
        (".env.example", "# keep me\nPORT=3000"),
        ("a.js", "process.env.PORT + process.env.API_KEY"),
    ]);
    assert_eq!(project.run(&["--write"]).0, 0);
    let text = fs::read_to_string(project.0.join(".env.example")).unwrap();
    assert_eq!(text, "# keep me\nPORT=3000\nAPI_KEY=\n");
    assert_eq!(project.run(&[]).0, 0);
}

#[test]
fn a_tracked_env_file_fails() {
    let project = Project::new(&[(".env", "A=1\n"), (".env.example", "A=\n"), ("a.js", "process.env.A1")]);
    project.git(&["init", "--quiet"]);
    let ignore = ["--ignore", "A1"];
    assert_eq!(project.run(&ignore).0, 0);
    project.git(&["add", "--force", ".env", ".env.example"]);
    let (code, text) = project.run(&ignore);
    assert_eq!(code, 1);
    assert!(text.contains("Tracked by git"), "{text}");
}

#[test]
fn unused_names_only_fail_when_asked() {
    let project = Project::new(&[(".env.example", "OLD=\n"), ("a.js", "")]);
    assert_eq!(project.run(&[]).0, 0);
    assert_eq!(project.run(&["--unused"]).0, 1);
}

#[test]
fn bad_input_is_an_error() {
    let project = Project::new(&[("a.js", "")]);
    assert_eq!(project.run(&["--nope"]).0, 2);
    assert_eq!(project.run(&["missing-folder"]).0, 2);
    assert_eq!(project.run(&["--example", "missing.env"]).0, 2);
}
