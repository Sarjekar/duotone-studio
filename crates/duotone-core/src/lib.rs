#[forbid(unsafe_code)]
pub mod color;
#[forbid(unsafe_code)]
pub mod config;
#[forbid(unsafe_code)]
pub mod dither;
#[forbid(unsafe_code)]
pub mod gif_codec;
#[forbid(unsafe_code)]
pub mod matrices;
#[forbid(unsafe_code)]
pub mod media;
#[forbid(unsafe_code)]
pub mod pe_audit;
#[forbid(unsafe_code)]
pub mod png_codec;
#[forbid(unsafe_code)]
pub mod preprocess;
#[forbid(unsafe_code)]
pub mod raster;

pub mod pool;
pub mod win_job;
pub mod win_metrics;
pub mod win_wic;

pub use color::{Rgb, Rgba};
pub use config::{
    Algorithm, AlphaMode, BayerSize, ColorMode, DitherConfig, DuotonePreset, GridMode,
    HalftoneSize, OutputFormat, OutputSizing, PalettePreset, PhotoAdjustments, PixelShape,
    VideoQuality,
};
pub use dither::{DitherScratch, dither_image, dither_rgba_frame, dither_rgba_frame_preview};
pub use media::{
    ImageFrame, MediaKind, ProgressUpdate, RenderSummary, detect_media_kind, load_image,
    resolve_output_path,
};
pub use raster::rasterize_grid;
