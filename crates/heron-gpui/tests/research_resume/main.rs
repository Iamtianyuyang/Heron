use std::fs;

use heron_app::open_project;

mod association;
mod checkpoint;
mod fixture;

#[test]
#[ignore = "requires the pinned DDPM PDF and two author files under tmp/dev/migration/ddpm-fixture/project"]
fn resumes_ddpm_sampling_without_overwriting_the_author() {
    let root = fixture::prepare();
    println!("HERON_RESEARCH_RESUME_ROOT={}", root.display());
    let project = root.join("project");
    let data = root.join("data");
    let original = fs::read_to_string(project.join(fixture::SOURCE)).unwrap();
    let mut source = open_project(&project, &data).unwrap();
    association::connect(&mut source);
    let registry = source.registry().file.clone();
    let margins = source.margin_positions().to_vec();
    let reading = source.reading_state().unwrap();
    let context = source.research_copy_context().unwrap();
    let plan = context.preview().unwrap();
    assert_eq!(plan.file_count(), 4);
    let receipt = context.create(&plan).unwrap();
    assert_eq!(receipt.root, plan.destination());
    assert!(receipt
        .root
        .starts_with(data.canonicalize().unwrap().join("research-copies")));
    drop(context);
    source.close().unwrap();
    drop(source);
    let mut copy = open_project(&receipt.root, &data).unwrap();
    assert_eq!(copy.registry().file, registry);
    assert_eq!(copy.margin_positions(), margins);
    assert_eq!(copy.reading_state().unwrap(), reading);
    assert_eq!(
        copy.research_copy_baseline().unwrap().unwrap(),
        receipt.baseline_id
    );
    let saved = checkpoint::edit_and_pin(&copy);
    copy.save_reading_position(fixture::PAPER, 1, Some(2))
        .unwrap();
    copy.close().unwrap();
    drop(copy);
    fixture::capture_closed_database(&root);

    let mut reopened = open_project(&receipt.root, &data).unwrap();
    checkpoint::resume(&reopened, &saved);
    let edited = checkpoint::check_diff(&reopened, &saved, &original);
    checkpoint::external_edits(&reopened, &saved, &edited);
    assert_eq!(reopened.registry().file, registry);
    assert_eq!(reopened.margin_positions(), margins);
    reopened.close().unwrap();
    drop(reopened);
    assert_eq!(
        fs::read_to_string(receipt.root.join(fixture::SOURCE)).unwrap(),
        edited
    );
    fixture::check_originals(&project);
}
