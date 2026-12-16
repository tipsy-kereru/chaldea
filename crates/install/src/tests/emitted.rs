use super::*;

const MAX_BYTES: usize = 4500;

fn check_budget(text: &str) {
    assert_eq!(text.matches(START).count(), 1);
    assert_eq!(text.matches(END).count(), 1);
    let first = text.find(START).unwrap();
    let last = text.find(END).unwrap();
    assert!(first < last);
    assert!(last + END.len() - first <= MAX_BYTES);
}

#[test]
fn fresh_install_block_is_within_budget_and_check_is_idempotent() {
    let f = Fixture::new();
    f.install();
    let block = text(&f.agents);
    check_budget(&block);
    for route in [
        "chal:run",
        "chal:persistent",
        "chal:route",
        "chal:init",
        "chal:update",
        "chal:discover",
        "chal:respond",
    ] {
        assert!(block.contains(route), "missing route: {route}");
    }
    assert!(block.contains(&format!("Chaldea version: {}", *VERSION)));
    let expected = text(package().join("templates/portable-block.md"))
        .replace("{version}", &VERSION)
        .replace("{skill_root}", &serde_json::to_string(&f.skills).unwrap());
    assert_eq!(block.as_bytes(), expected.as_bytes());
    let before = f.snapshot();
    f.check(0);
    f.install();
    assert_eq!(before, f.snapshot());
}

#[test]
fn upgrade_from_large_091_block_shrinks_within_budget() {
    let f = Fixture::new();
    let old = format!(
        "{START}\n## Chaldea workflow routing\nChaldea version: 0.9.1\n{}{END}\n",
        "Verbose 0.9.1 managed prose line.\n".repeat(240)
    );
    assert!(old.len() > MAX_BYTES);
    let original = format!("# user rules\n\n{old}\n## after\nkeep\n");
    write(&f.agents, &original);
    for name in names() {
        let current = text(package().join(format!("skills/{name}/SKILL.md")))
            .replacen(
                &format!("\nname: {name}\n"),
                &format!("\nname: chal-{name}\n"),
                1,
            )
            .replacen(
                &format!("metadata: {{\"version\": \"{}\"}}", *VERSION),
                "metadata: {\"version\": \"0.9.1\"}",
                1,
            );
        write(f.skills.join(format!("chal-{name}/SKILL.md")), current);
    }
    f.check(1);
    f.install();
    f.check(0);
    let result = text(&f.agents);
    assert!(result.starts_with("# user rules\n\n") && result.ends_with("\n## after\nkeep\n"));
    assert!(!result.contains("Verbose 0.9.1"));
    check_budget(&result);
    assert!(backups(&f.agents).contains(&original.into_bytes()));
}
