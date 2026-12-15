//! Small line diff used by `--diff`-style logging for template/lineinfile.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    Remove,
    Add,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

pub fn lcs_diff(old: &[String], new: &[String]) -> Vec<DiffLine> {
    const MAX_LINES: usize = 700;
    if old.len() + new.len() > MAX_LINES {
        return diff_fallback(old, new);
    }

    let n = old.len();
    let m = new.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[i] == new[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            out.push(DiffLine {
                kind: DiffKind::Same,
                text: old[i].clone(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: DiffKind::Remove,
                text: old[i].clone(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: DiffKind::Add,
                text: new[j].clone(),
            });
            j += 1;
        }
    }
    for line in &old[i..] {
        out.push(DiffLine {
            kind: DiffKind::Remove,
            text: line.clone(),
        });
    }
    for line in &new[j..] {
        out.push(DiffLine {
            kind: DiffKind::Add,
            text: line.clone(),
        });
    }
    out
}

fn diff_fallback(old: &[String], new: &[String]) -> Vec<DiffLine> {
    const KEEP: usize = 100;
    let mut out = Vec::new();
    let head = KEEP.min(old.len()).min(new.len());
    for index in 0..head {
        if old[index] == new[index] {
            out.push(DiffLine {
                kind: DiffKind::Same,
                text: old[index].clone(),
            });
        } else {
            out.push(DiffLine {
                kind: DiffKind::Remove,
                text: old[index].clone(),
            });
            out.push(DiffLine {
                kind: DiffKind::Add,
                text: new[index].clone(),
            });
        }
    }
    if old.len() > head * 2 || new.len() > head * 2 {
        out.push(DiffLine {
            kind: DiffKind::Same,
            text: "… (中间省略，文件过大)".to_owned(),
        });
    }
    let old_start = old.len().saturating_sub(KEEP).max(head);
    let new_start = new.len().saturating_sub(KEEP).max(head);
    for offset in 0..KEEP {
        let old_index = old_start + offset;
        let new_index = new_start + offset;
        if old_index >= old.len() || new_index >= new.len() {
            break;
        }
        if old[old_index] == new[new_index] {
            out.push(DiffLine {
                kind: DiffKind::Same,
                text: old[old_index].clone(),
            });
        } else {
            out.push(DiffLine {
                kind: DiffKind::Remove,
                text: old[old_index].clone(),
            });
            out.push(DiffLine {
                kind: DiffKind::Add,
                text: new[new_index].clone(),
            });
        }
    }
    out
}
