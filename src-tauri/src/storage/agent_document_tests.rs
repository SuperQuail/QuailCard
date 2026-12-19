use super::*;
use crate::{
    agent_models::{AgentMessage, AgentSession},
    services::agent_ports::AgentRepository,
    storage::testutil::TempDir,
};
use std::fs;

#[test]
/// 超过 50 篇的展开目录按输入顺序去重，末尾失效引用不能被 30 条结果上限遮蔽。
fn expanded_selection_is_exact_and_validated_before_search() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    fs::create_dir(root.path().join("dir")).unwrap();
    let mut paths: Vec<_> = (0..80).map(|n| format!("dir/{n}.md")).collect();
    for path in &paths {
        fs::write(root.path().join(path), "common").unwrap();
    }
    paths.push(paths[0].clone());
    assert_eq!(files.validate_selection(&paths).unwrap(), paths[..80]);
    assert!(files.documents.0.lock().unwrap().is_empty());
    assert_eq!(
        files.search("79.md", &paths).unwrap()["notes"][0]["path"],
        "dir/79.md"
    );
    fs::create_dir(root.path().join("folder.md")).unwrap();
    for bad in [
        "dir/",
        "folder.md",
        "missing.md",
        "dir//0.md",
        "../x.md",
        "dir\\0.md",
        ".private/a.md",
        "dir/0.txt",
        "/dir/0.md",
        "",
    ] {
        paths.push(bad.into());
        assert!(files.search("common", &paths).is_err(), "{bad}");
        paths.pop();
    }
}

#[test]
/// 全库预热后收窄、切换再移除范围，派生片段和正文均复用同一份已校验文档。
fn warm_search_respects_current_selection_and_reuses_parsing() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    fs::write(
        root.path().join("a.qdeck"),
        r#"{"cards":[{"id":"c","front":"alpha","back":"answer"}]}"#,
    )
    .unwrap();
    fs::write(
        root.path().join("b.qword"),
        r#"{"words":[{"id":"w","word":"beta","meaning":"含义"}]}"#,
    )
    .unwrap();
    fs::write(root.path().join(".hidden.md"), "alpha").unwrap();
    assert_eq!(
        files.search("alpha", &[]).unwrap()["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let first = files.document("a.qdeck", MAX_RANGE_READ_BYTES).unwrap();
    assert!(first.search_text().unwrap().contains("alpha"));
    assert!(!first.search_text().unwrap().contains("front"));
    assert_eq!(
        files.read("a.qdeck").unwrap(),
        files.read_large("a.qdeck").unwrap()
    );
    assert!(Arc::ptr_eq(
        &first,
        &files.document("a.qdeck", MAX_RANGE_READ_BYTES).unwrap()
    ));
    assert_eq!(
        files.search("alpha", &["b.qword".into()]).unwrap()["notes"],
        json!([])
    );
    assert_eq!(
        files.search("beta", &["a.qdeck".into()]).unwrap()["notes"],
        json!([])
    );
    assert_eq!(
        files.search("beta", &[]).unwrap()["notes"][0]["path"],
        "b.qword"
    );
    fs::write(root.path().join("a.qdeck"), "{invalid alpha").unwrap();
    assert_eq!(files.search("alpha", &[]).unwrap()["notes"], json!([]));
}

#[test]
/// 同长度覆盖并还原 mtime 后仍需识别新版本，移动及删除不允许旧路径命中。
fn changes_moves_and_deletion_invalidate_content() {
    let root = TempDir::new();
    let files = AgentFiles::new(root.path()).unwrap();
    let path = root.path().join("a.md");
    fs::write(&path, "old").unwrap();
    let old = files.read("a.md").unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    // Unix 的 ctime 来自粗粒度时钟，覆盖前先跨过一个节拍才能体现为新版本。
    #[cfg(unix)]
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "new").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let new = files.read_large("a.md").unwrap();
    assert_eq!(new["content"], "new");
    assert_ne!(new["hash"], old["hash"]);
    let moved = root.path().join("b.md");
    fs::rename(path, &moved).unwrap();
    assert!(files.read("a.md").is_err());
    assert!(files.search("new", &["a.md".into()]).is_err());
    assert_eq!(
        files.search("new", &[]).unwrap()["notes"][0]["path"],
        "b.md"
    );
    fs::remove_file(moved).unwrap();
    assert!(files.read_large("b.md").is_err());
    assert!(files.documents.0.lock().unwrap().is_empty());
}

#[cfg(any(unix, windows))]
#[test]
/// 已预热的目录变成外部链接后，读取、搜索和存在性检查都要重新过沙箱。
fn cached_parent_replaced_by_link_is_denied() {
    let root = TempDir::new();
    let outside = TempDir::new();
    let dir = root.path().join("dir");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.md"), "inside").unwrap();
    fs::write(outside.path().join("a.md"), "secret").unwrap();
    let files = AgentFiles::new(root.path()).unwrap();
    files.read("dir/a.md").unwrap();
    fs::rename(&dir, root.path().join(".old")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), &dir).unwrap();
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&dir)
        .arg(outside.path())
        .output()
        .unwrap()
        .status
        .success());
    assert!(files.exists("dir/a.md").is_err());
    assert!(files.read("dir/a.md").is_err());
    assert!(files.read_large("dir/a.md").is_err());
    assert!(files.search("", &["dir/a.md".into()]).is_err());
    assert_eq!(files.search("", &[]).unwrap()["notes"], json!([]));
}

#[test]
/// 实例结束即释放正文，不允许同名文档跨库命中；普通读取不能借大文件缓存绕过上限。
fn cache_lifetime_and_size_limits() {
    let roots = [TempDir::new(), TempDir::new()];
    let files = AgentFiles::new(roots[0].path()).unwrap();
    let other = AgentFiles::new(roots[1].path()).unwrap();
    fs::write(roots[1].path().join("a.md"), "other").unwrap();
    fs::write(roots[0].path().join("a.md"), "a".repeat(300_000)).unwrap();
    files.read_large("a.md").unwrap();
    assert!(files.read("a.md").is_err());
    assert_eq!(other.read("a.md").unwrap()["content"], "other");
    let weak = Arc::downgrade(&other.document("a.md", MAX_RANGE_READ_BYTES).unwrap());
    drop(other);
    assert!(weak.upgrade().is_none());
    for i in 0..=MAX_ENTRIES {
        let path = format!("{i}.md");
        fs::write(roots[0].path().join(&path), "x").unwrap();
        files.read(&path).unwrap();
    }
    let entries = files.documents.0.lock().unwrap();
    assert_eq!(entries.len(), MAX_ENTRIES);
    assert_eq!(entries.front().unwrap().path, "1.md");
    drop(entries);
    for i in 0..3 {
        let path = format!("big{i}.md");
        fs::write(roots[0].path().join(&path), "x".repeat(3_000_000)).unwrap();
        files.document(&path, MAX_RANGE_READ_BYTES).unwrap();
    }
    let entries = files.documents.0.lock().unwrap();
    assert!(entries.iter().map(|e| e.bytes()).sum::<usize>() <= MAX_BYTES);
    assert!(entries.iter().all(|e| e.path != "big0.md"));
}

#[test]
/// 范围收窄时旧摘要及收据不再进入当前上下文，本地消息仍可查看。
fn narrow_selection_replaces_summary_at_history_boundary() {
    let mut session = AgentSession {
        selected_paths: vec!["old.md".into()],
        summary: "old.md".into(),
        messages: vec![AgentMessage {
            id: "last".into(),
            kind: "note".into(),
            content: "old.md".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    AgentFiles::restrict_history(&mut session, &["old.md".into(), "new.md".into()]);
    assert_eq!(session.summary, "old.md");
    AgentFiles::restrict_history(&mut session, &["new.md".into()]);
    assert!(!session.summary.contains("old.md"));
    assert_eq!(session.summary_through.as_deref(), Some("last"));
    assert_eq!(session.messages[0].content, "old.md");
}
