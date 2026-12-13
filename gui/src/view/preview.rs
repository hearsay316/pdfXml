//! 右边的“批注概览”：总数、页数、每种类型有几条，和每一条注释的摘要。

use crate::service::AnnotationOverview;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Icon, IconName, Sizable, StyledExt, Theme};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{div, px, IntoElement, ParentElement, Styled};

pub(super) fn card(overview: &AnnotationOverview, theme: &Theme) -> impl IntoElement {
    // 标题右边的小标签：有注释时显示一共几条。
    let mut header_right = div().h_flex().items_center().gap_2();
    if overview.total_annotations > 0 {
        header_right = header_right.child(
            Tag::secondary()
                .small()
                .rounded_full()
                .child(format!("{} 条", overview.total_annotations)),
        );
    }

    let mut body = div()
        .v_flex()
        .gap_2()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scrollbar();

    if overview.rows.is_empty() {
        body = body.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .py_10()
                .child(
                    Icon::new(IconName::Inbox)
                        .large()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    Label::new("暂无批注数据")
                        .text_sm()
                        .font_medium()
                        .text_color(theme.foreground),
                )
                .child(
                    Label::new("选择文件后点击「预览批注」")
                        .text_xs()
                        .text_color(theme.muted_foreground),
                ),
        );
    } else {
        for row in overview.rows.iter() {
            body = body.child(
                div()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Tag::secondary()
                                    .small()
                                    .rounded_full()
                                    .child(row.annotation_type.clone()),
                            )
                            .child(
                                Label::new(format!("第 {} 页", row.page))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(div().flex_1())
                            .child(
                                Label::new(format!("#{}", row.index))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .when(!row.contents.is_empty(), |this| {
                        this.child(
                            Label::new(row.contents.clone())
                                .text_sm()
                                .text_color(theme.foreground),
                        )
                    }),
            );
        }
    }

    // 每种类型几条
    let mut counts = div().v_flex().gap_4();
    if !overview.type_counts.is_empty() {
        let mut chips = div().h_flex().flex_wrap().gap_1();
        for (type_name, count) in &overview.type_counts {
            chips = chips.child(
                Tag::secondary()
                    .small()
                    .rounded_full()
                    .child(format!("{} · {}", type_name, count)),
            );
        }
        counts = counts.child(chips);
    }

    div()
        .h_full()
        .w(px(380.))
        .flex_none()
        .v_flex()
        .gap_4()
        .p_5()
        .rounded_lg()
        .bg(theme.background)
        .border_1()
        .border_color(theme.border)
        .child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(
                            Label::new("批注概览")
                                .text_base()
                                .font_semibold()
                                .text_color(theme.foreground),
                        )
                        .child(
                            Label::new("转换或预览后显示详情")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(header_right),
        )
        .child(
            div()
                .h_flex()
                .gap_3()
                .child(stat(
                    theme,
                    overview.total_annotations.to_string(),
                    "批注总数",
                ))
                .child(stat(theme, overview.total_pages.to_string(), "页数")),
        )
        .child(counts)
        .child(body)
}

// 一格数字：上面是数，下面是说明。
fn stat(theme: &Theme, value: String, caption: &'static str) -> impl IntoElement {
    div()
        .flex_1()
        .rounded_md()
        .bg(theme.muted)
        .p_3()
        .v_flex()
        .gap_1()
        .child(
            Label::new(value)
                .text_2xl()
                .font_bold()
                .text_color(theme.foreground),
        )
        .child(
            Label::new(caption)
                .text_xs()
                .text_color(theme.muted_foreground),
        )
}
