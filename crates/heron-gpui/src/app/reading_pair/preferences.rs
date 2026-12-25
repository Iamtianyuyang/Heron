use super::*;
use heron_app::{AppError, PreferenceWrite, SplitLayout, StrokeMode};

#[cfg(test)]
mod tests;

const SAVING: &str = "正在保存阅读显示设置，请稍后重试";

impl HeronApp {
    pub(in crate::app) fn guard_preference_write(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_reading_write(cx) {
            return true;
        }
        if self
            .session
            .as_ref()
            .is_none_or(|session| !session.preferences_pending())
        {
            return false;
        }
        if self.status.tone != Tone::Error {
            self.status = Status {
                tone: Tone::Info,
                message: SAVING.into(),
            };
        }
        cx.notify();
        true
    }

    pub(super) fn save_stroke(&mut self, mode: StrokeMode, cx: &mut Context<Self>) {
        self.close_stroke_menu(cx);
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let request = session.request_stroke_mode(mode);
        self.dispatch_preference(request, cx);
    }

    pub(super) fn save_split(&mut self, layout: SplitLayout, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let request = session.request_split_layout(layout);
        self.dispatch_preference(request, cx);
    }

    pub(in crate::app) fn save_sidebar(
        &mut self,
        layout: heron_app::SidebarLayout,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let request = session.request_sidebar_layout(layout);
        self.dispatch_preference(request, cx);
    }

    pub(super) fn dispatch_preference(
        &mut self,
        request: Result<Option<PreferenceWrite>, AppError>,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let write = match request {
            Ok(write) => write,
            Err(error) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: format!("阅读显示设置未保存：{error}"),
                };
                None
            }
        };
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Some(write) = write else {
            if !session.preferences_pending() {
                if self.status.message == SAVING {
                    self.status = Status {
                        tone: Tone::Success,
                        message: "阅读显示设置已保存".into(),
                    };
                }
                self.flush_selection(cx);
            }
            return;
        };
        let generation = session.generation();
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(session) = app
                    .session
                    .as_mut()
                    .filter(|session| session.generation() == generation)
                {
                    let next = session.finish_preferences(result);
                    app.dispatch_preference(next, cx);
                }
            });
        })
        .detach();
    }
}
