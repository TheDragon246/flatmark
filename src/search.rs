pub struct SearchState {
    pub query: String,
    pub visible: bool,
    pub matches: Vec<usize>,
    pub current_match: usize,
    pub attempted: bool,
    cached_lowercase: String,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            visible: false,
            matches: Vec::new(),
            current_match: 0,
            attempted: false,
            cached_lowercase: String::new(),
        }
    }
}

impl SearchState {
    pub fn invalidate_cache(&mut self, content: &str) {
        self.cached_lowercase = content.to_lowercase();
    }

    pub fn update(&mut self) {
        self.matches.clear();
        self.current_match = 0;
        if self.query.is_empty() {
            return;
        }
        let query_lower = self.query.to_lowercase();
        let mut start = 0;
        while let Some(pos) = self.cached_lowercase[start..].find(&query_lower) {
            self.matches.push(start + pos);
            start += pos + query_lower.len();
        }
    }

    pub fn clear(&mut self) {
        self.matches.clear();
        self.current_match = 0;
        self.attempted = false;
    }

    pub fn next(&mut self) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        self.current_match = (self.current_match + 1) % self.matches.len();
        Some(self.matches[self.current_match])
    }

    pub fn prev(&mut self) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        if self.current_match == 0 {
            self.current_match = self.matches.len() - 1;
        } else {
            self.current_match -= 1;
        }
        Some(self.matches[self.current_match])
    }

    pub fn current_offset(&self) -> Option<usize> {
        self.matches.get(self.current_match).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_state(content: &str, query: &str) -> SearchState {
        let mut s = SearchState::default();
        s.invalidate_cache(content);
        s.query = query.to_string();
        s.update();
        s
    }

    #[test]
    fn finds_all_matches() {
        let s = make_state("hello world hello", "hello");
        assert_eq!(s.matches.len(), 2);
        assert_eq!(s.matches[0], 0);
        assert_eq!(s.matches[1], 12);
    }

    #[test]
    fn case_insensitive() {
        let s = make_state("Hello HELLO hElLo", "hello");
        assert_eq!(s.matches.len(), 3);
    }

    #[test]
    fn empty_query_no_matches() {
        let s = make_state("hello", "");
        assert!(s.matches.is_empty());
    }

    #[test]
    fn no_match_found() {
        let s = make_state("hello", "xyz");
        assert!(s.matches.is_empty());
    }

    #[test]
    fn next_wraps_around() {
        let mut s = make_state("a a a", "a");
        assert_eq!(s.current_match, 0);
        assert_eq!(s.next(), Some(2));
        assert_eq!(s.current_match, 1);
        assert_eq!(s.next(), Some(4));
        assert_eq!(s.current_match, 2);
        assert_eq!(s.next(), Some(0));
        assert_eq!(s.current_match, 0);
    }

    #[test]
    fn prev_wraps_around() {
        let mut s = make_state("a a a", "a");
        assert_eq!(s.current_match, 0);
        assert_eq!(s.prev(), Some(4));
        assert_eq!(s.current_match, 2);
        assert_eq!(s.prev(), Some(2));
        assert_eq!(s.current_match, 1);
    }

    #[test]
    fn next_empty_returns_none() {
        let mut s = make_state("hello", "xyz");
        assert_eq!(s.next(), None);
    }

    #[test]
    fn prev_empty_returns_none() {
        let mut s = make_state("hello", "xyz");
        assert_eq!(s.prev(), None);
    }

    #[test]
    fn current_offset_with_matches() {
        let s = make_state("abc abc", "abc");
        assert_eq!(s.current_offset(), Some(0));
    }

    #[test]
    fn current_offset_no_matches() {
        let s = make_state("hello", "xyz");
        assert_eq!(s.current_offset(), None);
    }

    #[test]
    fn clear_resets_state() {
        let mut s = make_state("hello hello", "hello");
        assert_eq!(s.matches.len(), 2);
        s.attempted = true;
        s.clear();
        assert!(s.matches.is_empty());
        assert_eq!(s.current_match, 0);
        assert!(!s.attempted);
        assert_eq!(s.query, "hello");
    }

    #[test]
    fn invalidate_cache_updates_content() {
        let mut s = make_state("hello", "hello");
        assert_eq!(s.matches.len(), 1);
        s.invalidate_cache("goodbye");
        s.update();
        assert!(s.matches.is_empty());
    }
}
