use super::{params, require_project, Database, OptionalExtension, WorkspaceError};
use std::collections::BTreeMap;

mod pair;
pub use pair::ReadingPairPreference;

/// A project without a stored choice shows every regular wire. Only the
/// absence of a row resolves to this default; a saved `auto`, `focus` or
/// `hidden` row keeps exactly the mode the user picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokeMode {
    Auto,
    Focus,
    #[default]
    All,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollapsedPane {
    Paper,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitLayout {
    pub ratio: f32,
    pub collapsed: Option<CollapsedPane>,
}

impl Default for SplitLayout {
    fn default() -> Self {
        Self {
            ratio: 0.5,
            collapsed: None,
        }
    }
}

impl SplitLayout {
    pub fn validate(self) -> Result<(), WorkspaceError> {
        if !(0.1..=0.9).contains(&self.ratio) {
            return Err(WorkspaceError::Validation("无效的双栏比例。".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SidebarLayout {
    pub width: Option<u16>,
    pub regions_height: Option<u16>,
}

impl SidebarLayout {
    pub fn validate(self) -> Result<(), WorkspaceError> {
        if self
            .width
            .is_some_and(|width| !(204..=540).contains(&width))
        {
            return Err(WorkspaceError::Validation("无效的导航栏宽度。".into()));
        }
        if self
            .regions_height
            .is_some_and(|height| !(96..=620).contains(&height))
        {
            return Err(WorkspaceError::Validation("无效的区域列表高度。".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReadingPreferences {
    pub stroke_mode: StrokeMode,
    pub split: SplitLayout,
    pub sidebar: SidebarLayout,
}

impl Database {
    pub fn reading_preferences(
        &self,
        project_key: &str,
    ) -> Result<ReadingPreferences, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        let row = connection
            .query_row(
                "SELECT stroke_mode, split_ratio, collapsed_pane, sidebar_width, regions_height
                 FROM workspace_reading_preferences WHERE project_key = ?1",
                [project_key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get(1)?,
                        row.get::<_, Option<String>>(2)?,
                        SidebarLayout {
                            width: row.get(3)?,
                            regions_height: row.get(4)?,
                        },
                    ))
                },
            )
            .optional()?;
        let Some((mode, ratio, pane, sidebar)) = row else {
            return Ok(ReadingPreferences::default());
        };
        let stroke_mode = match mode.as_str() {
            "auto" => StrokeMode::Auto,
            "focus" => StrokeMode::Focus,
            "all" => StrokeMode::All,
            "hidden" => StrokeMode::Hidden,
            _ => return Err(WorkspaceError::Validation("无效的连线显示模式。".into())),
        };
        let collapsed = match pane.as_deref() {
            Some("paper") => Some(CollapsedPane::Paper),
            Some("source") => Some(CollapsedPane::Source),
            None => None,
            _ => return Err(WorkspaceError::Validation("无效的收起侧。".into())),
        };
        let split = SplitLayout { ratio, collapsed };
        split.validate()?;
        sidebar.validate()?;
        Ok(ReadingPreferences {
            stroke_mode,
            split,
            sidebar,
        })
    }

    pub fn save_reading_preferences(
        &self,
        project_key: &str,
        preferences: ReadingPreferences,
    ) -> Result<(), WorkspaceError> {
        self.save_reading_choices(project_key, preferences, &[])
    }

    pub fn save_reading_choices(
        &self,
        project_key: &str,
        preferences: ReadingPreferences,
        pairs: &[ReadingPairPreference],
    ) -> Result<(), WorkspaceError> {
        self.save_reading_choices_with_layouts(project_key, preferences, pairs, &BTreeMap::new())
    }

    pub fn save_reading_choices_with_layouts(
        &self,
        project_key: &str,
        preferences: ReadingPreferences,
        pairs: &[ReadingPairPreference],
        layouts: &BTreeMap<(String, String), Option<String>>,
    ) -> Result<(), WorkspaceError> {
        for pair in pairs {
            pair.validate()?;
        }
        let split = preferences.split;
        split.validate()?;
        let sidebar = preferences.sidebar;
        sidebar.validate()?;
        let value = match preferences.stroke_mode {
            StrokeMode::Auto => "auto",
            StrokeMode::Focus => "focus",
            StrokeMode::All => "all",
            StrokeMode::Hidden => "hidden",
        };
        let pane = split.collapsed.map(|pane| match pane {
            CollapsedPane::Paper => "paper",
            CollapsedPane::Source => "source",
        });
        self.run_write(|connection| {
            require_project(connection, project_key)?;
            connection.execute(
                "INSERT INTO workspace_reading_preferences
                     (project_key, stroke_mode, split_ratio, collapsed_pane, sidebar_width, regions_height)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(project_key) DO UPDATE SET stroke_mode = excluded.stroke_mode,
                     split_ratio = excluded.split_ratio, collapsed_pane = excluded.collapsed_pane,
                     sidebar_width = excluded.sidebar_width, regions_height = excluded.regions_height",
                params![project_key, value, split.ratio, pane, sidebar.width, sidebar.regions_height],
            )?;
            for pair in pairs {
                pair.save(connection, project_key)?;
            }
            for ((document_path, source_path), layout) in layouts {
                if let Some(layout_json) = layout {
                    connection.execute(
                        "INSERT INTO workspace_wire_layouts
                             (project_key, document_path, source_path, layout_json)
                             VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(project_key, document_path, source_path) DO UPDATE SET
                             layout_json = excluded.layout_json",
                        params![project_key, document_path, source_path, layout_json],
                    )?;
                } else {
                    connection.execute(
                        "DELETE FROM workspace_wire_layouts
                         WHERE project_key = ?1 AND document_path = ?2 AND source_path = ?3",
                        params![project_key, document_path, source_path],
                    )?;
                }
            }
            Ok(())
        })
    }

    pub fn wire_layouts(
        &self,
        project_key: &str,
    ) -> Result<BTreeMap<(String, String), String>, WorkspaceError> {
        let connection = self.connect().map_err(WorkspaceError::Database)?;
        require_project(&connection, project_key)?;
        let mut statement = connection.prepare(
            "SELECT document_path, source_path, layout_json
             FROM workspace_wire_layouts WHERE project_key = ?1
             ORDER BY document_path, source_path",
        )?;
        let mut rows = statement.query([project_key])?;
        let mut layouts = BTreeMap::new();
        while let Some(row) = rows.next()? {
            layouts.insert((row.get(0)?, row.get(1)?), row.get(2)?);
        }
        Ok(layouts)
    }
}
