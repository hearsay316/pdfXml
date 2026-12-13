//! 图形的外观：方框、圆、直线、多边形、折线。实线和虚线在这里画，
//! 斜面、内凹、下划线三种边框只写字典，交给阅读器。

use super::*;

// 外观流开头的背景填充：把整块画布涂成背景色。没有背景色时是空串，调用方不用再判断。
pub(in crate::pdf) fn background_commands(
    background: Option<(f32, f32, f32)>,
    width: f32,
    height: f32,
) -> String {
    match background {
        Some((r, g, b)) => format!("{r} {g} {b} rg\n0 0 {width} {height} re\nf\n"),
        None => String::new(),
    }
}

impl PdfAnnotationExporter {
    // 方框注释的外观流。边框往里缩半个线宽，线正好压在 `/Rect` 的边界上；有填充色时一并填充。
    // 没有矩形就不生成外观。
    pub(in crate::pdf) fn build_square_ap_stream(
        annotation: &SquareAnnotation,
    ) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let inset = line_width / 2.0;
        let draw_width = (width - line_width).max(0.0);
        let draw_height = (height - line_width).max(0.0);
        let color = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });

        let fill = annotation
            .interior_color
            .as_deref()
            .and_then(Color::from_hex);
        let paint = match (&fill, line_width > 0.0) {
            (Some(_), true) => "B",
            (Some(_), false) => "f",
            (None, true) => "S",
            (None, false) => "n",
        };
        let content = format!(
            "q\n{} {} {} RG\n{}{} w\n{}{} {} {} {} re\n{}\nQ\n",
            color.r,
            color.g,
            color.b,
            fill.as_ref()
                .map(|c| format!("{} {} {} rg\n", c.r, c.g, c.b))
                .unwrap_or_default(),
            line_width,
            Self::border_dash_commands(&annotation.base),
            inset,
            inset,
            draw_width,
            draw_height,
            paint,
        );

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
            (
                "Matrix",
                lopdf::Object::Array(vec![
                    lopdf::Object::Integer(1),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(1),
                    lopdf::Object::Integer(0),
                    lopdf::Object::Integer(0),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 圆注释的外观流。PDF 里没有画椭圆的命令，这里用四段三次贝塞尔曲线拼出来，
    // 系数 0.5523 是让曲线最接近圆弧的经验值。外接矩形不是正方形时画出来是椭圆。
    pub(in crate::pdf) fn build_circle_ap_stream(
        annotation: &CircleAnnotation,
    ) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let inset = line_width / 2.0;
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let fill = annotation
            .interior_color
            .as_deref()
            .and_then(Color::from_hex);
        let has_fill = fill.is_some();

        let rx = ((width - line_width).max(0.0)) / 2.0;
        let ry = ((height - line_width).max(0.0)) / 2.0;
        let cx = inset + rx;
        let cy = inset + ry;
        let k = 0.552_284_8_f32;
        let ox = rx * k;
        let oy = ry * k;

        let mut content = format!(
            "q\n{} {} {} RG\n{} w\n",
            stroke.r, stroke.g, stroke.b, line_width
        );
        if let Some(fill) = &fill {
            content.push_str(&format!("{} {} {} rg\n", fill.r, fill.g, fill.b));
        }
        content.push_str(&format!(
            "{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{}\nQ\n",
            cx + rx, cy,
            cx + rx, cy + oy, cx + ox, cy + ry, cx, cy + ry,
            cx - ox, cy + ry, cx - rx, cy + oy, cx - rx, cy,
            cx - rx, cy - oy, cx - ox, cy - ry, cx, cy - ry,
            cx + ox, cy - ry, cx + rx, cy - oy, cx + rx, cy,
            if has_fill { if line_width > 0.0 { "b" } else { "f" } }
                else if line_width > 0.0 { "S" } else { "n" }
        ));

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 画线段端点的小图形：开箭头、闭合箭头、方块、圆、菱形、短横线、斜杠。
    //
    // `(tip_x, tip_y)` 是端点的位置，`(base_x, base_y)` 是线上另一点，两点决定朝向。
    // `R` 开头的样式（反向箭头）把朝向反过来之后按对应的普通样式画；不认识的样式按开箭头画。
    pub(in crate::pdf) fn build_arrowhead_path(
        tip_x: f32,
        tip_y: f32,
        base_x: f32,
        base_y: f32,
        size: f32,
        style: &str,
    ) -> Option<String> {
        // 返回一小段 PDF 路径命令，由调用方拼进外观流。
        let style = style.trim();
        if style.is_empty() || style.eq_ignore_ascii_case("None") {
            return None;
        }

        if matches!(style, "ROpenArrow" | "RClosedArrow") {
            return Self::build_arrowhead_path(
                tip_x,
                tip_y,
                tip_x * 2.0 - base_x,
                tip_y * 2.0 - base_y,
                size,
                if style == "ROpenArrow" {
                    "OpenArrow"
                } else {
                    "ClosedArrow"
                },
            );
        }
        let dx = tip_x - base_x;
        let dy = tip_y - base_y;
        let length = (dx * dx + dy * dy).sqrt();
        if length <= f32::EPSILON {
            return None;
        }

        let ux = dx / length;
        let uy = dy / length;
        let px = -uy;
        let py = ux;
        let arrow_len = size.max(6.0);
        let arrow_half_width = (arrow_len * 0.45).max(3.0);
        let bx = tip_x - ux * arrow_len;
        let by = tip_y - uy * arrow_len;
        let lx = bx + px * arrow_half_width;
        let ly = by + py * arrow_half_width;
        let rx = bx - px * arrow_half_width;
        let ry = by - py * arrow_half_width;

        match style {
            "OpenArrow" => Some(format!(
                "{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\n",
                lx, ly, tip_x, tip_y, rx, ry, tip_x, tip_y
            )),
            "ClosedArrow" => Some(format!(
                "{} {} m\n{} {} l\n{} {} l\nh\nB\n",
                lx, ly, tip_x, tip_y, rx, ry
            )),
            "Square" => {
                let half = arrow_half_width.max(3.0);
                Some(format!(
                    "{} {} {} {} re\nB\n",
                    tip_x - half,
                    tip_y - half,
                    half * 2.0,
                    half * 2.0
                ))
            }
            "Circle" => {
                let r = arrow_half_width.max(3.0);
                let k = 0.552_284_8_f32;
                let ox = r * k;
                let oy = r * k;
                Some(format!(
                    "{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\nB\n",
                    tip_x + r, tip_y,
                    tip_x + r, tip_y + oy, tip_x + ox, tip_y + r, tip_x, tip_y + r,
                    tip_x - ox, tip_y + r, tip_x - r, tip_y + oy, tip_x - r, tip_y,
                    tip_x - r, tip_y - oy, tip_x - ox, tip_y - r, tip_x, tip_y - r,
                    tip_x + ox, tip_y - r, tip_x + r, tip_y - oy, tip_x + r, tip_y,
                ))
            }
            "Diamond" => Some(format!(
                "{} {} m\n{} {} l\n{} {} l\n{} {} l\nh\nB\n",
                tip_x + ux * arrow_half_width,
                tip_y + uy * arrow_half_width,
                tip_x + px * arrow_half_width,
                tip_y + py * arrow_half_width,
                tip_x - ux * arrow_half_width,
                tip_y - uy * arrow_half_width,
                tip_x - px * arrow_half_width,
                tip_y - py * arrow_half_width,
            )),
            "Butt" | "Slash" => {
                let slant = if style == "Slash" { 0.5 } else { 0.0 };
                Some(format!(
                    "{} {} m\n{} {} l\nS\n",
                    tip_x + (px + ux * slant) * arrow_half_width,
                    tip_y + (py + uy * slant) * arrow_half_width,
                    tip_x - (px + ux * slant) * arrow_half_width,
                    tip_y - (py + uy * slant) * arrow_half_width,
                ))
            }
            _ => Some(format!(
                "{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\n",
                lx, ly, tip_x, tip_y, rx, ry, tip_x, tip_y
            )),
        }
    }

    // 直线注释的外观流：起点到终点的一条线段，两端再画端点样式（`head` 在起点，`tail` 在终点）。
    // 线宽为 0 时线和端点图形都不画。没有矩形、起点或终点时不生成外观。
    pub(in crate::pdf) fn build_line_ap_stream(
        annotation: &LineAnnotation,
    ) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let line_width = annotation.width;
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let start = Self::parse_point(annotation.start.as_deref()?)?;
        let end = Self::parse_point(annotation.end.as_deref()?)?;
        let sx = (start.0 - rect.left) as f32;
        let sy = (start.1 - rect.bottom) as f32;
        let ex = (end.0 - rect.left) as f32;
        let ey = (end.1 - rect.bottom) as f32;

        let mut content = format!(
            "q\n{} {} {} RG\n{} {} {} rg\n{} w\n{} {} m\n{} {} l\n{}\n[] 0 d\n",
            stroke.r,
            stroke.g,
            stroke.b,
            stroke.r,
            stroke.g,
            stroke.b,
            line_width,
            sx,
            sy,
            ex,
            ey,
            if line_width > 0.0 { "S" } else { "n" }
        );

        if let Some(path) = (line_width > 0.0)
            .then(|| {
                Self::build_arrowhead_path(sx, sy, ex, ey, line_width * 4.0, &annotation.head_style)
            })
            .flatten()
        {
            content.push_str(&path);
        }
        if let Some(path) = (line_width > 0.0)
            .then(|| {
                Self::build_arrowhead_path(ex, ey, sx, sy, line_width * 4.0, &annotation.tail_style)
            })
            .flatten()
        {
            content.push_str(&path);
        }
        content.push_str("Q\n");

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }

    // 多边形和折线共用的外观流。多边形会闭合路径，并且只有多边形才用填充色，折线不填充。
    // 顶点不是成对的坐标时不生成外观。
    pub(in crate::pdf) fn build_polygon_ap_stream(
        annotation: &PolygonAnnotation,
    ) -> Option<lopdf::Object> {
        let rect = annotation.base.rect.as_ref()?;
        let width = ((rect.right - rect.left).abs() as f32).max(1.0);
        let height = ((rect.top - rect.bottom).abs() as f32).max(1.0);
        let stroke = annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(Color {
                r: 0.894,
                g: 0.259,
                b: 0.204,
            });
        let coords = annotation.vertices.as_deref()?;
        let raw_values: Vec<f64> = coords
            .split_whitespace()
            .flat_map(|pair| pair.split(','))
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect();
        if raw_values.len() < 4 || !raw_values.len().is_multiple_of(2) {
            return None;
        }

        let mut points = Vec::new();
        for chunk in raw_values.chunks(2) {
            points.push((
                (chunk[0] - rect.left) as f32,
                (chunk[1] - rect.bottom) as f32,
            ));
        }
        let (first_x, first_y) = points[0];
        let mut path = format!("{} {} m\n", first_x, first_y);
        for (x, y) in points.iter().skip(1) {
            path.push_str(&format!("{} {} l\n", x, y));
        }
        if annotation.is_closed {
            path.push_str("h\n");
        }

        let fill_color = if annotation.is_closed {
            annotation.interior_color.as_deref()
        } else {
            None
        };
        let fill = fill_color.and_then(Color::from_hex);
        let paint = match (&fill, annotation.width > 0.0) {
            (Some(_), true) => "B",
            (Some(_), false) => "f",
            (None, true) => "S",
            (None, false) => "n",
        };
        let content = format!(
            "q\n{} {} {} RG\n{}{} w\n{}{}\nQ\n",
            stroke.r,
            stroke.g,
            stroke.b,
            fill.as_ref()
                .map(|c| format!("{} {} {} rg\n", c.r, c.g, c.b))
                .unwrap_or_default(),
            annotation.width,
            path,
            paint
        );

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            ("FormType", lopdf::Object::Integer(1)),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary(lopdf::Dictionary::new()),
            ),
        ]);

        Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }
}
