/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_ROM_BUFFER_H
#define NV_RS_ROM_BUFFER_H
#ifdef NV_RS_ROM_HOST_FIXTURE
#include <stddef.h>
#else
#include <linux/types.h>
#endif
/* CPU-owned u32-sized source/cache storage; never a DMA allocation. */
void *nv_rs_rom_buffer_alloc(size_t bytes);
void nv_rs_rom_buffer_free(void *buffer);
#ifndef NV_RS_ROM_HOST_FIXTURE
/* Lab-only read-only VBIOS copies (gp106_vbios_prom), keyed by gpu_id
 * (domain << 16 | bus << 8 | slot). Never a VBIOS source for the driver. */
int nv_rs_rom_lab_publish(u32 gpu_id, const void *bytes, size_t len);
int nv_rs_rom_lab_copy(u32 gpu_id, void *dst, size_t max_len, size_t *out_len);
ssize_t nv_rs_rom_lab_read(u32 gpu_id, char __user *dst, size_t len, loff_t *pos);
void nv_rs_rom_lab_release_all(void);
#endif
#endif
