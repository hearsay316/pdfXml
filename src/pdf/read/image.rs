//! 图章里的图片：从注释字典或者外观流里找到图片对象，转成 base64 的数据地址。

use super::*;
use ::image::{DynamicImage, ImageFormat, RgbaImage};
use base64::Engine;
use std::io::Cursor;

impl PdfAnnotationExporter {
    // 从图章注释的外观里把图片找出来，转回 XFDF 用的 data URL。
    // 找不到图片、或者图片格式暂时不支持时返回 `Ok(None)` 并告警，图章本身照常读出来。
    pub(in crate::pdf) fn stamp_image_data_from_annotation(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<String>> {
        let ap = match dict.get(b"AP") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let ap_dict = match ap.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let normal_ap = match ap_dict.get(b"N") {
            Ok(obj) => obj,
            Err(_) => return Ok(None),
        };
        Self::stamp_image_data_from_ap_stream(document, normal_ap)
    }

    // 在外观流（Form XObject）的资源里找图片。优先用名为 `Im0` 的那个（写 PDF 时用的就是这个名字）；
    // 否则要恰好只有一张图片才用它，有多张时不替调用方挑。
    fn stamp_image_data_from_ap_stream(
        document: &lopdf::Document,
        ap_obj: &lopdf::Object,
    ) -> Result<Option<String>> {
        let ap_stream = match Self::resolve_object(document, ap_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => {
                warn!("Stamp 注释的 AP/N 不是流对象，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let subtype = ap_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Form") {
            warn!("Stamp 注释的 AP/N 不是 Form XObject，跳过 imagedata 导出");
            return Ok(None);
        }

        let resources = match ap_stream.dict.get(b"Resources") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let resources_dict = match resources.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP Resources 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let xobjects = match resources_dict.get(b"XObject") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let xobjects_dict = match xobjects.as_dict() {
            Ok(dict) => dict,
            Err(_) => {
                warn!("Stamp 注释的 AP XObject 不是字典，跳过 imagedata 导出");
                return Ok(None);
            }
        };

        if let Ok(image_obj) = xobjects_dict.get(b"Im0") {
            return Self::image_data_url_from_xobject(document, image_obj);
        }

        let mut image_candidates = Vec::new();
        for (_, obj) in xobjects_dict.iter() {
            let resolved = Self::resolve_object(document, obj)?;
            if let lopdf::Object::Stream(stream) = resolved {
                let subtype = stream.dict.get(b"Subtype").ok().and_then(Self::object_name);
                if subtype.as_deref() == Some("Image") {
                    image_candidates.push(obj);
                }
            }
        }

        if image_candidates.len() == 1 {
            return Self::image_data_url_from_xobject(document, image_candidates[0]);
        }

        if !image_candidates.is_empty() {
            warn!("Stamp 注释的 AP 含多个图片 XObject，暂不支持自动选择");
        }
        Ok(None)
    }

    // 把图像 XObject 重新编码成 PNG，写成 data URL。只支持 8 位 RGB 的图片，透明通道只认 8 位灰度的 `/SMask`；
    // 其他格式（灰度、CMYK、16 位、带索引色……）直接跳过。
    fn image_data_url_from_xobject(
        document: &lopdf::Document,
        image_obj: &lopdf::Object,
    ) -> Result<Option<String>> {
        let image_stream = match Self::resolve_object(document, image_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => return Ok(None),
        };
        let subtype = image_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Image") {
            return Ok(None);
        }

        let width = match Self::dict_integer(document, &image_stream.dict, b"Width")? {
            Some(v) if v > 0 => v as u32,
            _ => {
                warn!("Stamp 图片缺少有效 Width，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let height = match Self::dict_integer(document, &image_stream.dict, b"Height")? {
            Some(v) if v > 0 => v as u32,
            _ => {
                warn!("Stamp 图片缺少有效 Height，跳过 imagedata 导出");
                return Ok(None);
            }
        };
        let bits_per_component =
            Self::dict_integer(document, &image_stream.dict, b"BitsPerComponent")?.unwrap_or(8);
        if bits_per_component != 8 {
            warn!(
                "Stamp 图片 BitsPerComponent={} 暂不支持",
                bits_per_component
            );
            return Ok(None);
        }
        let color_space = match image_stream.dict.get(b"ColorSpace") {
            Ok(obj) => Self::resolve_object(document, obj)
                .ok()
                .and_then(Self::object_name),
            Err(_) => None,
        };
        if color_space.as_deref() != Some("DeviceRGB") {
            warn!("Stamp 图片 ColorSpace={:?} 暂不支持", color_space);
            return Ok(None);
        }

        let rgb_bytes = if image_stream.dict.get(b"Filter").is_ok() {
            match image_stream.decompressed_content() {
                Ok(bytes) => bytes,
                Err(err) => {
                    warn!("解压 Stamp 图片流失败: {}", err);
                    return Ok(None);
                }
            }
        } else {
            image_stream.content.clone()
        };
        let expected_rgb_len = (width as usize) * (height as usize) * 3;
        if rgb_bytes.len() != expected_rgb_len {
            warn!(
                "Stamp 图片 RGB 数据长度不匹配: got {}, expected {}",
                rgb_bytes.len(),
                expected_rgb_len
            );
            return Ok(None);
        }

        let alpha_bytes = match image_stream.dict.get(b"SMask") {
            Ok(mask_obj) => match Self::decode_smask_alpha(document, mask_obj, width, height)? {
                Some(bytes) => bytes,
                None => return Ok(None),
            },
            Err(_) => vec![255; (width as usize) * (height as usize)],
        };

        let mut rgba_bytes = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for (rgb, alpha) in rgb_bytes
            .as_chunks::<3>()
            .0
            .iter()
            .zip(alpha_bytes.iter().copied())
        {
            rgba_bytes.extend_from_slice(rgb);
            rgba_bytes.push(alpha);
        }

        let Some(rgba_image) = RgbaImage::from_raw(width, height, rgba_bytes) else {
            warn!("重建 Stamp RGBA 图片失败");
            return Ok(None);
        };

        let dynamic = DynamicImage::ImageRgba8(rgba_image);
        let mut output = Cursor::new(Vec::new());
        if let Err(err) = dynamic.write_to(&mut output, ImageFormat::Png) {
            warn!("编码 Stamp PNG 失败: {}", err);
            return Ok(None);
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(output.into_inner());
        Ok(Some(format!("data:image/png;base64,{}", encoded)))
    }

    // 读出 `/SMask` 透明通道每个像素的 alpha 值。只认和图片同尺寸的 8 位灰度图，对不上时返回 `None`。
    fn decode_smask_alpha(
        document: &lopdf::Document,
        smask_obj: &lopdf::Object,
        expected_width: u32,
        expected_height: u32,
    ) -> Result<Option<Vec<u8>>> {
        let smask_stream = match Self::resolve_object(document, smask_obj)? {
            lopdf::Object::Stream(stream) => stream,
            _ => {
                warn!("Stamp 图片 SMask 不是流对象");
                return Ok(None);
            }
        };
        let subtype = smask_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(Self::object_name);
        if subtype.as_deref() != Some("Image") {
            warn!("Stamp 图片 SMask 不是 Image XObject");
            return Ok(None);
        }

        let width =
            Self::dict_integer(document, &smask_stream.dict, b"Width")?.unwrap_or_default() as u32;
        let height =
            Self::dict_integer(document, &smask_stream.dict, b"Height")?.unwrap_or_default() as u32;
        if width != expected_width || height != expected_height {
            warn!(
                "Stamp 图片 SMask 尺寸不匹配: {}x{} vs {}x{}",
                width, height, expected_width, expected_height
            );
            return Ok(None);
        }
        let bits_per_component =
            Self::dict_integer(document, &smask_stream.dict, b"BitsPerComponent")?.unwrap_or(8);
        if bits_per_component != 8 {
            warn!(
                "Stamp 图片 SMask BitsPerComponent={} 暂不支持",
                bits_per_component
            );
            return Ok(None);
        }
        let color_space = match smask_stream.dict.get(b"ColorSpace") {
            Ok(obj) => Self::resolve_object(document, obj)
                .ok()
                .and_then(Self::object_name),
            Err(_) => None,
        };
        if color_space.as_deref() != Some("DeviceGray") {
            warn!("Stamp 图片 SMask ColorSpace={:?} 暂不支持", color_space);
            return Ok(None);
        }

        let alpha = if smask_stream.dict.get(b"Filter").is_ok() {
            match smask_stream.decompressed_content() {
                Ok(bytes) => bytes,
                Err(err) => {
                    warn!("解压 Stamp SMask 流失败: {}", err);
                    return Ok(None);
                }
            }
        } else {
            smask_stream.content.clone()
        };
        let expected_len = (expected_width as usize) * (expected_height as usize);
        if alpha.len() != expected_len {
            warn!(
                "Stamp 图片 SMask 数据长度不匹配: got {}, expected {}",
                alpha.len(),
                expected_len
            );
            return Ok(None);
        }
        Ok(Some(alpha))
    }

    // ---- 读 PDF 字典的小工具。值常常是间接引用，所以每个都先顺着引用取到真正的对象。 ----
}
