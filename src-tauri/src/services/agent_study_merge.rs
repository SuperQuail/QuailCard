//! 每一层只合并相邻完整章节。单章过大或合并无法缩小时原样保留。
use super::{batch, estimate, CommandError, Outcome, Phase, Session};
use serde_json::json;

/// 只降级每章首行标题，避免替换正文中的 Markdown、代码注释或公式。
fn join(notes: Vec<String>) -> String {
    let mut output = String::from("# 学习笔记");
    for note in notes {
        output.push_str("\n\n#");
        output.push_str(&note);
    }
    output
}

/// 每轮至少消去四分之一的章节才继续，防止孤立大章节反复参与近线性轮数的扫描。
pub(super) async fn combine(
    session: &mut Session<'_>,
    mut notes: Vec<String>,
) -> Result<String, CommandError> {
    while notes.len() > 1 {
        let previous = notes.len();
        let mut phase = Phase::new(session.available, true);
        let mut queue = batch::pack(notes, phase.budget, |s| estimate(&json!(s).to_string()));
        phase.total = queue.len();
        notes = Vec::with_capacity(previous);
        while let Some(mut group) = queue.pop_front() {
            if group.len() == 1 {
                notes.append(&mut group);
                phase.completed += 1;
                (session.report)(phase.event(0, None))?;
                continue;
            }
            match session
                .request(&mut phase, json!(group).to_string())
                .await?
            {
                Outcome::Note(note) => notes.push(note),
                Outcome::Split(_) if group.len() > 2 => {
                    let right = group.split_off(group.len() / 2);
                    queue.push_front(right);
                    queue.push_front(group);
                    phase.total += 1;
                }
                Outcome::Split(_) => {
                    // 两章已是最小合并单元；继续分割可能破坏代码围栏和证明步骤。
                    notes.append(&mut group);
                    phase.completed += 1;
                    (session.report)(phase.event(0, None))?;
                }
            }
        }
        if previous - notes.len() < previous.div_ceil(4) {
            return Ok(join(notes));
        }
    }
    notes.pop().ok_or_else(super::super::service::empty)
}
