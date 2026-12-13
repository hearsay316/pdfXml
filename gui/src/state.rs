//! 窗口的状态：转换方向、三个输入框、转换设置、预览出来的数据、状态条上的文字。
//! 用户点了什么以后做的事在 `actions.rs`，界面在 `view/`。

use crate::service::{self, AnnotationOverview, ConversionMode};
use gpui_kit::component::input::InputState;
use gpui_kit::{App, AppContext, Context, Entity, Window};

pub struct PdfXmlGuiApp {
    pub(super) mode: ConversionMode,
    pub(super) xfdf_path: Entity<InputState>,
    pub(super) pdf_path: Entity<InputState>,
    pub(super) output_dir: Entity<InputState>,
    pub(super) settings: service::ConvertSettings,
    pub(super) overview: AnnotationOverview,
    pub(super) status_message: String,
    pub(super) error_message: Option<String>,
}

impl PdfXmlGuiApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            mode: ConversionMode::XfdfToPdf,
            xfdf_path: cx.new(|cx| InputState::new(window, cx)),
            pdf_path: cx.new(|cx| InputState::new(window, cx)),
            output_dir: cx.new(|cx| InputState::new(window, cx)),
            settings: service::ConvertSettings::default(),
            overview: AnnotationOverview::default(),
            status_message: "准备就绪".to_string(),
            error_message: None,
        }
    }

    // 读一个输入框里现在的文字。
    pub(super) fn read_input(entity: &Entity<InputState>, cx: &App) -> String {
        entity.read(cx).value().to_string()
    }

    // 改一个输入框里的文字。
    pub(super) fn set_input_value(
        entity: &Entity<InputState>,
        value: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = value.into();
        entity.update(cx, |input, cx| input.set_value(value, window, cx));
    }

    // 状态条显示一条出错的消息。
    pub(super) fn set_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_message = Some(message.into());
        cx.notify();
    }

    // 状态条显示一条成功的消息，上一次的错误清掉。
    pub(super) fn set_success(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_message = None;
        self.status_message = message.into();
        cx.notify();
    }
}
