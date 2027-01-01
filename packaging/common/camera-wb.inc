
// Kehpt modification to LibRaw's C interface, 2026-12-15.
// SPDX-License-Identifier: LGPL-2.1-only
// Let LibRaw handle missing or already-applied white balance using its
// native parameter. Keep the version-specific structure inside LibRaw.
extern "C" DllDef void kehpt_libraw_camera_wb(libraw_data_t *lr)
{
    if (lr)
        lr->params.use_camera_wb = 1;
}

// Kehpt addition, 2027-01-01. Read after open, before unpacking the raster.
// Keep LibRaw's version-specific struct layout on this side of the ABI.
// The output holds width, height, flip, margins and the DNG default crop.
extern "C" DllDef int kehpt_libraw_frame_v1(libraw_data_t *lr, unsigned *out)
{
    if (!lr || !lr->parent_class || !out)
        return 0;
    const libraw_image_sizes_t &s = lr->sizes;
    // Do not approximate rotated Fuji sensors or non-square pixels.
    if (static_cast<LibRaw *>(lr->parent_class)->is_fuji_rotated() ||
        !(s.pixel_aspect >= 0.995 && s.pixel_aspect <= 1.005) ||
        s.flip < 0 || s.flip > 7 || !s.width || !s.height)
        return 0;
    out[0] = s.width;
    out[1] = s.height;
    out[2] = static_cast<unsigned>(s.flip);
    out[3] = s.left_margin;
    out[4] = s.top_margin;
    // A vendor's optional in-camera aspect crop is not a DNG default crop.
    const libraw_raw_inset_crop_t &r = s.raw_inset_crops[0];
    if (lr->idata.dng_version && (r.cwidth || r.cheight))
    {
        out[5] = r.cleft;
        out[6] = r.ctop;
        out[7] = r.cwidth;
        out[8] = r.cheight;
    }
    else
    {
        out[5] = s.left_margin;
        out[6] = s.top_margin;
        out[7] = s.width;
        out[8] = s.height;
    }
    return 1;
}
