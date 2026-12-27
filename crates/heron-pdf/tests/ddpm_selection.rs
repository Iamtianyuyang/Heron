//! Optional integration fixture from the local, unmodified DDPM example.
use heron_pdf::{NormalizedRect, PdfDocument};
#[test]
#[ignore = "requires the public DDPM paper via HERON_DDPM_SAMPLE"]
fn ddpm_selected_text_keeps_equation_and_algorithms_separate() {
    let doc =
        PdfDocument::open(std::env::var_os("HERON_DDPM_SAMPLE").expect("set HERON_DDPM_SAMPLE"))
            .unwrap();
    let rows = |page, x, y, w, h| {
        doc.page_text(page)
            .unwrap()
            .lines_in_rect(NormalizedRect {
                x,
                y,
                width: w,
                height: h,
            })
            .into_iter()
            .map(|r| r.text)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let formula = rows(1, 0.170552, 0.859716, 0.660123, 0.054976);
    let train = rows(3, 0.170552, 0.101422, 0.322700, 0.121327);
    let sample = rows(3, 0.500614, 0.101422, 0.328834, 0.120379);
    println!("{formula}\n{train}\n{sample}");
    assert!(formula.contains("arbitrary timestep") && formula.contains("(4)"));
    assert!(train.contains("Training") && !train.contains("Sampling"));
    assert!(sample.contains("Sampling") && !sample.contains("Training"));
    assert!(train.contains("Take gradient descent step on"));
    assert_eq!(train.matches('∥').count(), 2);
    assert!(sample.contains("return") && sample.lines().count() == 7);
    assert!(sample.contains("1−αt") && !sample.contains("11−−"));
}
