# Mosyn Studio Open XML Template Schema (`<mosyn-template version="1">`)

Mosyn Studio supports a self-contained, human-readable Open XML template format for exchanging compositions, layers, animations, text styling, groups, and effect stacks without bundling binary assets.

## Root Structure

```xml
<?xml version="1.0" encoding="UTF-8"?>
<mosyn-template version="1">
  <scene id="..." format_version="1" title="My Template" scene_type="scene"
         width="1920" height="1080" export_width="1920" export_height="1080"
         fps_num="3000" duration_ms="5000" auto_duration="true"
         background="rgba(0.08,0.09,0.12,1)" precompose="off"
         re_timing_method="off" re_timing_in_mark_ms="0"
         re_timing_out_mark_ms="5000" re_timing_adapt_frame_rate="false"
         modified_epoch_ms="0">
    <bookmarks>
      <bookmark time_ms="1500" label="Beat Drop"/>
    </bookmarks>
    <media-info>
      <media key="clip.mp4" path="clip.mp4" width="1920" height="1080"
             duration_ms="5000" has_audio="true" has_video="true"/>
    </media-info>
    <layers>
      <!-- Z-order contract: TOP (first child) = FRONTMOST layer -->
      <layer id="1" label="Title" type="text" blend="normal" start_ms="0" end_ms="5000" ...>
        <speed-map value="1"/>
        <transform>
          <location value="0,0,0"/>
          <pivot value="0,0"/>
          <scale value="1,1"/>
          <orientation value="0"/>
          <size value="1"/>
          <rotation value="0">
            <keyframe time_ms="0" value="0" smoothing="none">
              <easing type="cubic_bezier" x1="0.42" y1="0" x2="0.58" y2="1"/>
            </keyframe>
            <keyframe time_ms="1000" value="360" smoothing="auto"/>
          </rotation>
          <opacity value="1"/>
          <skew value="0,0"/>
        </transform>
        <fill-color value="rgba(1,1,1,1)"/>
        <text font_family="Inter" font_style="Regular" align="center" v_align="middle"
              box_mode="auto_width" box_width="720" case_transform="none" ...>
          <content>Hello Mosyn</content>
          <size value="72"/>
          <color value="rgba(1,1,1,1)"/>
          <line-height value="1.2"/>
          <tracking value="0"/>
          <typewriter-start value="0"/>
          <typewriter-end value="1"/>
        </text>
        <gain value="1"/>
        <effects>
          <effect instance_id="1" effect_id="color_exposure" enabled="true">
            <param name="exposure" kind="float" value="0.5"/>
          </effect>
        </effects>
      </layer>
    </layers>
  </scene>
</mosyn-template>
```

## Key Conventions

- **Z-order Contract:** `<layers>` are listed **top-to-bottom = front-to-back** (first `<layer>` matches `scene.elements[0]`).
- **Layer Types (`type`):** `shape`, `drawing`, `scene` (group container), `text`, `audio`, `camera`, `null_object`.
- **Group Modes (`group_mode`):** `normal`, `mask` (top child masks layers below), `exclude` (top child punches out layers below). Children live inside `<nested-scene>`.
- **Live Shapes (`<live-shape kind="...">`):** All 20 parametric kinds (`rect`, `round_rect`, `circle`, `ellipse`, `triangle`, `quad`, `penta`, `poly`, `star`, `arc`, `pie`, `arrow`, `line`, `wide_line`, `plus`, `moon`, `multifoil`, `stamp`, `teardrop`, `callout_round_rect`).
- **Blend Modes (`blend`):** All 29 kebab-case `BlendingMode` names (e.g., `normal`, `multiply`, `screen`, `overlay`, `clipping-mask`, `color-dodge`, `luminance`, ...).
- **Colors:** Exported losslessly as `rgba(r,g,b,a)` in `[0.0, 1.0]` sRGB straight alpha. Importer also accepts `#RRGGBB` and `#RRGGBBAA` hex for hand-authored templates.
- **Easing (`<easing type="...">`):** `linear`, `cubic_bezier`, `step`, `bounce`, `elastic`, `elastic_step`, `cyclic`, `random`, and recursive `reversed`.
- **Effects (`<effect>`):** All 80 data-driven effect IDs with typed `<param kind="float|int|bool|color|vec2|vec3|vec4|quat|texture|text">`, including keyframes on keyable parameters.

## Security Limits

The parser in `crates/dm-storage/src/xml_template.rs` enforces:

| Guard | Limit |
| --- | --- |
| Maximum file / payload size | `16 MiB` (`MAX_XML_BYTES`), checked before reading from disk |
| Maximum element nesting depth | `64` (`MAX_XML_DEPTH`) |
| Maximum total element count | `50,000` (`MAX_XML_ELEMENTS`) |
| Maximum `reversed` easing recursion | `8` |
| XXE / Entity Expansion protection | `<!DOCTYPE ...>`, processing instructions, and custom `&entity;` refs are rejected |
| Numeric validation | All floats checked with `.is_finite()` (`NaN` / `Inf` rejected); bounds enforced on dimensions, FPS, and duration |
| Error handling | Zero `unwrap()` calls in library code; returns structured `StorageError` variants |
