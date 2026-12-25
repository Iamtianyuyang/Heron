use super::*;

pub(super) fn filename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub(super) fn line_range((start, end): (u32, u32)) -> String {
    if start == end {
        format!("L{start}")
    } else {
        format!("L{start}–{end}")
    }
}

fn meaningful(value: &str, region: &Region) -> bool {
    if value.is_empty()
        || value == region.id
        || value.starts_with("reg_gpui_")
        || value.starts_with("lnk_gpui_")
        || value.starts_with("lnk_wire_")
    {
        return false;
    }
    let Some(area) = &region.theory.area else {
        return true;
    };
    value != format!("第 {} 页 · 原文框", area.page)
        && !value
            .strip_prefix(&format!("第 {} 页 · 第 ", area.page))
            .and_then(|tail| tail.strip_suffix(" 行"))
            .is_some_and(|line| line.parse::<u32>().is_ok())
}

pub(super) fn paper_title(region: &Region, route: Option<&Route>) -> String {
    let extracted = match route {
        Some(Route::Located { title, .. }) => Some(title.as_ref()),
        _ => None,
    };
    [
        Some(region.label.as_str()),
        extracted,
        Some(region.theory.start.text.as_str()),
    ]
    .into_iter()
    .flatten()
    .flat_map(str::lines)
    .map(str::trim)
    .find(|title| meaningful(title, region))
    .unwrap_or_else(|| filename(&region.theory.path))
    .replace('\t', " ")
}

pub(super) fn page_label(region: &Region) -> Option<String> {
    region
        .theory
        .area
        .as_ref()
        .map(|area| format!("第 {} 页", area.page))
}

pub(super) struct Target<'item> {
    pub(super) name: &'item str,
    pub(super) file: &'item str,
    pub(super) range: String,
}

impl<'item> Target<'item> {
    pub(super) fn new(code: &'item CodeAnchor, route: Option<&'item Route>) -> Self {
        let file = filename(&code.path);
        let (lines, symbol) = match route {
            Some(Route::Located { lines, symbol, .. }) => (*lines, symbol.as_deref()),
            _ => ((code.start, code.end), code.symbol.as_deref()),
        };
        let name = symbol
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(file);
        Self {
            name,
            file,
            range: line_range(lines),
        }
    }

    pub(super) fn description(&self, path: &str) -> String {
        if self.name == self.file {
            format!("{path} · {}", self.range)
        } else {
            format!("{} · {path} · {}", self.name, self.range)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::legacy_contract_file;

    #[test]
    fn extracted_caption_and_verified_lines_replace_generated_names_and_saved_positions() {
        let mut file = legacy_contract_file();
        let region = &mut file.regions[0];
        region.id = "reg_gpui_221".into();
        region.label = region.id.clone();
        let code = &mut file.links[0].code;
        code.path = "源码/diffusion_utils.py".into();
        code.start = 194;
        code.end = 194;
        let route = Route::Located {
            title: "Algorithm 2 Sampling".into(),
            color: tokens::ACCENT,
            symbol: Some("p_sample_loop".into()),
            file: "diffusion_utils.py".into(),
            lines: (199, 199),
        };
        assert_eq!(paper_title(region, Some(&route)), "Algorithm 2 Sampling");
        let target = Target::new(code, Some(&route));
        assert_eq!(target.name, "p_sample_loop");
        assert_eq!(target.range, "L199");
        assert_eq!(
            target.description(&code.path),
            "p_sample_loop · 源码/diffusion_utils.py · L199"
        );
        assert_eq!(line_range((194, 194)), "L194");
        assert_eq!(line_range((194, 199)), "L194–199");
    }

    #[test]
    fn generated_page_and_line_labels_do_not_survive_a_redirect() {
        let mut file = legacy_contract_file();
        let region = &mut file.regions[0];
        region.theory.path = "papers/ddpm.pdf".into();
        region.theory.start.text.clear();
        region.theory.area = Some(heron_domain::links::PageArea {
            page: 4,
            left: 10_000,
            top: 250_000,
            right: 490_000,
            bottom: 360_000,
            digest: "a".repeat(64),
        });
        assert_eq!(page_label(region).as_deref(), Some("第 4 页"));
        for generated in ["第 4 页 · 第 194 行", "第 4 页 · 原文框"] {
            region.label = generated.into();
            assert_eq!(paper_title(region, None), "ddpm.pdf");
        }
        region.label = "第 4 页 · 反向采样".into();
        assert_eq!(paper_title(region, None), "第 4 页 · 反向采样");
    }

    #[test]
    fn fallbacks_use_real_text_and_filenames_without_inventing_a_title_or_symbol() {
        let mut file = legacy_contract_file();
        let region = &mut file.regions[0];
        region.label.clear();
        region.theory.start.text = "\n  反向过程\n参数说明".into();
        assert_eq!(paper_title(region, None), "反向过程");
        region.theory.start.text.clear();
        region.theory.path = "论文/扩散模型.pdf".into();
        assert_eq!(paper_title(region, None), "扩散模型.pdf");
        let code = &mut file.links[0].code;
        code.symbol = None;
        code.path = "源码/采样.py".into();
        let target = Target::new(code, None);
        assert_eq!(target.name, "采样.py");
        assert_eq!(
            target.description(&code.path),
            format!("源码/采样.py · {}", target.range)
        );
    }
}
