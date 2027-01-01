use super::*;

pub fn compare_code_blocks(left: &CodeBlock, right: &CodeBlock) -> Ordering {
    (&left.code.path, left.code.start, &left.id).cmp(&(
        &right.code.path,
        right.code.start,
        &right.id,
    ))
}

pub fn compare_regions(left: &Region, right: &Region) -> Ordering {
    left.theory
        .path
        .cmp(&right.theory.path)
        .then_with(|| left.theory.heading.cmp(&right.theory.heading))
        .then_with(|| left.theory.start.text.cmp(&right.theory.start.text))
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_evidence(left: &Evidence, right: &Evidence) -> Ordering {
    left.path
        .cmp(&right.path)
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_links(left: &Link, right: &Link) -> Ordering {
    left.theory
        .path
        .cmp(&right.theory.path)
        .then_with(|| left.theory.heading.cmp(&right.theory.heading))
        .then_with(|| left.code.path.cmp(&right.code.path))
        .then_with(|| left.code.start.cmp(&right.code.start))
        .then_with(|| left.id.cmp(&right.id))
}

pub fn compare_frame_ports(left: &FramePortSet, right: &FramePortSet) -> Ordering {
    left.owner.cmp(&right.owner)
}

pub fn compare_port_bindings(left: &PortBinding, right: &PortBinding) -> Ordering {
    left.link_id.cmp(&right.link_id)
}

pub fn compare_frame_links(left: &FrameLink, right: &FrameLink) -> Ordering {
    left.from_region_id
        .cmp(&right.from_region_id)
        .then_with(|| left.to_region_id.cmp(&right.to_region_id))
        .then_with(|| left.id.cmp(&right.id))
}

pub(super) fn frame_link_pair(frame_link: &FrameLink) -> (String, String) {
    if frame_link.from_region_id <= frame_link.to_region_id {
        (
            frame_link.from_region_id.clone(),
            frame_link.to_region_id.clone(),
        )
    } else {
        (
            frame_link.to_region_id.clone(),
            frame_link.from_region_id.clone(),
        )
    }
}
