use super::*;
use heron_domain::{
    links_yaml, CodeAnchor, FrameEndpoint, FrameLink, FrameOwner, FramePort, FrameSide,
};

fn port(id: &str, side: FrameSide, offset_milli: u16) -> FramePort {
    FramePort {
        id: id.into(),
        side,
        offset_milli,
    }
}

fn binding(link_id: &str, paper_port: Option<&str>, code_port: Option<&str>) -> PortBindingUpdate {
    PortBindingUpdate {
        link_id: link_id.into(),
        paper_port: paper_port.map(str::to_owned),
        code_port: code_port.map(str::to_owned),
    }
}

mod custom;
mod frame;
