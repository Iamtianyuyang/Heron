pub(super) struct LineOffsets {
    pub(super) start: usize,
    pub(super) content_end: usize,
    pub(super) next_start: usize,
}

pub(super) fn collect_lines(source: &str) -> Vec<LineOffsets> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    while start < bytes.len() {
        let newline = bytes[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|offset| start + offset);
        let (content_end, next_start) = match newline {
            Some(position) => {
                let content_end = if position > start && bytes[position - 1] == b'\r' {
                    position - 1
                } else {
                    position
                };
                (content_end, position + 1)
            }
            None => (bytes.len(), bytes.len()),
        };
        lines.push(LineOffsets {
            start,
            content_end,
            next_start,
        });
        start = next_start;
    }
    lines
}
