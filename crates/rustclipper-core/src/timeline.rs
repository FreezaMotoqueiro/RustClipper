//! Edição não destrutiva: lista de trechos mantidos, com desfazer/refazer.

use serde::{Deserialize, Serialize};

/// Trecho mantido do arquivo original, em nanossegundos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub start: i64,
    pub end: i64,
}

impl Range {
    pub fn len(self) -> i64 {
        (self.end - self.start).max(0)
    }
    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub duration: i64,
    kept: Vec<Range>,
    undo: Vec<Vec<Range>>,
    redo: Vec<Vec<Range>>,
}

impl Timeline {
    pub fn new(duration: i64) -> Self {
        let kept = vec![Range { start: 0, end: duration.max(0) }];
        Self { duration: duration.max(0), kept, undo: vec![], redo: vec![] }
    }

    pub fn kept(&self) -> &[Range] {
        &self.kept
    }
    pub fn output_duration(&self) -> i64 {
        self.kept.iter().map(|r| r.len()).sum()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn commit(&mut self, next: Vec<Range>) -> bool {
        if next == self.kept || next.iter().all(|r| r.is_empty()) {
            return false;
        }
        self.undo.push(std::mem::replace(&mut self.kept, next));
        self.redo.clear();
        true
    }

    /// Mantém apenas o que está dentro da seleção.
    pub fn keep_only(&mut self, sel: Range) -> bool {
        let next = self
            .kept
            .iter()
            .map(|r| Range { start: r.start.max(sel.start), end: r.end.min(sel.end) })
            .filter(|r| !r.is_empty())
            .collect();
        self.commit(next)
    }

    /// Remove a seleção e une o que sobrar.
    pub fn remove(&mut self, sel: Range) -> bool {
        if sel.is_empty() {
            return false;
        }
        let mut next = Vec::new();
        for r in &self.kept {
            let left = Range { start: r.start, end: r.end.min(sel.start) };
            let right = Range { start: r.start.max(sel.end), end: r.end };
            next.extend([left, right].into_iter().filter(|r| !r.is_empty()));
        }
        self.commit(next)
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.kept, prev));
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.kept, next));
        }
    }

    /// Se `pos` caiu em um trecho removido, devolve o início do próximo mantido.
    pub fn next_kept(&self, pos: i64) -> Option<i64> {
        self.kept.iter().find(|r| pos < r.end).map(|r| pos.max(r.start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(start: i64, end: i64) -> Range {
        Range { start, end }
    }

    #[test]
    fn cut_middle_join_and_undo() {
        let mut t = Timeline::new(100);
        assert!(t.remove(r(40, 60)));
        assert_eq!(t.kept(), [r(0, 40), r(60, 100)]);
        assert_eq!(t.output_duration(), 80);
        assert!(t.keep_only(r(10, 70)));
        assert_eq!(t.kept(), [r(10, 40), r(60, 70)]);
        assert_eq!(t.next_kept(45), Some(60));
        assert_eq!(t.next_kept(80), None);
        t.undo();
        t.undo();
        assert_eq!(t.kept(), [r(0, 100)]);
        t.redo();
        assert_eq!(t.output_duration(), 80);
    }

    #[test]
    fn refuses_to_remove_everything() {
        let mut t = Timeline::new(100);
        assert!(!t.remove(r(0, 100)));
        assert!(!t.can_undo());
        assert!(!t.keep_only(r(200, 300)));
    }
}
