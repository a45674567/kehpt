
// Kehpt modification to LibRaw's C interface, 2026-12-15.
// SPDX-License-Identifier: LGPL-2.1-only
// Let LibRaw handle missing or already-applied white balance using its
// native parameter. Keep the version-specific structure inside LibRaw.
extern "C" DllDef void kehpt_libraw_camera_wb(libraw_data_t *lr)
{
    if (lr)
        lr->params.use_camera_wb = 1;
}
