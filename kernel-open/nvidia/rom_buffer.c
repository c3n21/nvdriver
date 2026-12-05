/* SPDX-License-Identifier: MIT */
#ifdef NV_RS_ROM_HOST_FIXTURE
#include <stdlib.h>
#define kvzalloc(bytes, flags) calloc(1, (bytes))
#define kvfree(buffer) free(buffer)
#define GFP_KERNEL 0
#else
#include <linux/slab.h>
#include <linux/mm.h>
#endif
#include "rom_buffer.h"
void *nv_rs_rom_buffer_alloc(size_t bytes)
{
    /* CPU storage follows the constructor's u32 length. PROM acquisition and
     * physical FW allocation impose their own independent hardware bounds. */
    if (!bytes || bytes > 0xffffffffULL)
        return NULL;
    return kvzalloc(bytes, GFP_KERNEL);
}
void nv_rs_rom_buffer_free(void *buffer)
{
    kvfree(buffer);
}
#ifndef NV_RS_ROM_HOST_FIXTURE
#include <linux/mutex.h>
#include <linux/string.h>
#include <linux/uaccess.h>
#include <linux/fs.h>
/* Lab-only VBIOS copies (gp106_vbios_prom). Each slot owns one kvmalloc copy;
 * a republish for the same GPU replaces it, module exit frees all. */
#define NV_RS_ROM_LAB_SLOTS 8
static struct {
    u32 gpu_id;
    void *bytes;
    size_t len;
} nv_rs_rom_lab[NV_RS_ROM_LAB_SLOTS];
static DEFINE_MUTEX(nv_rs_rom_lab_lock);

int nv_rs_rom_lab_publish(u32 gpu_id, const void *bytes, size_t len)
{
    void *copy, *old = NULL;
    int i, free_slot = -1;

    if (!bytes || !len || len > 0x100000)
        return -EINVAL;
    copy = kvmalloc(len, GFP_KERNEL);
    if (!copy)
        return -ENOMEM;
    memcpy(copy, bytes, len);
    mutex_lock(&nv_rs_rom_lab_lock);
    for (i = 0; i < NV_RS_ROM_LAB_SLOTS; i++) {
        if (nv_rs_rom_lab[i].bytes && nv_rs_rom_lab[i].gpu_id == gpu_id)
            break;
        if (!nv_rs_rom_lab[i].bytes && free_slot < 0)
            free_slot = i;
    }
    if (i == NV_RS_ROM_LAB_SLOTS)
        i = free_slot;
    if (i < 0) {
        mutex_unlock(&nv_rs_rom_lab_lock);
        kvfree(copy);
        return -ENOSPC;
    }
    old = nv_rs_rom_lab[i].bytes;
    nv_rs_rom_lab[i].gpu_id = gpu_id;
    nv_rs_rom_lab[i].bytes = copy;
    nv_rs_rom_lab[i].len = len;
    mutex_unlock(&nv_rs_rom_lab_lock);
    kvfree(old);
    return 0;
}

int nv_rs_rom_lab_copy(u32 gpu_id, void *dst, size_t max_len, size_t *out_len)
{
    int result = -ENOENT;
    int i;

    if (!dst || !out_len)
        return -EINVAL;
    mutex_lock(&nv_rs_rom_lab_lock);
    for (i = 0; i < NV_RS_ROM_LAB_SLOTS; i++) {
        if (nv_rs_rom_lab[i].bytes && nv_rs_rom_lab[i].gpu_id == gpu_id) {
            if (nv_rs_rom_lab[i].len > max_len) {
                result = -EFBIG;
            } else {
                memcpy(dst, nv_rs_rom_lab[i].bytes, nv_rs_rom_lab[i].len);
                *out_len = nv_rs_rom_lab[i].len;
                result = 0;
            }
            break;
        }
    }
    mutex_unlock(&nv_rs_rom_lab_lock);
    return result;
}

ssize_t nv_rs_rom_lab_read(u32 gpu_id, char __user *dst, size_t len, loff_t *pos)
{
    ssize_t result = 0;
    int i;

    mutex_lock(&nv_rs_rom_lab_lock);
    for (i = 0; i < NV_RS_ROM_LAB_SLOTS; i++) {
        if (nv_rs_rom_lab[i].bytes && nv_rs_rom_lab[i].gpu_id == gpu_id) {
            result = simple_read_from_buffer(dst, len, pos, nv_rs_rom_lab[i].bytes,
                                             nv_rs_rom_lab[i].len);
            break;
        }
    }
    mutex_unlock(&nv_rs_rom_lab_lock);
    return result;
}

void nv_rs_rom_lab_release_all(void)
{
    int i;

    mutex_lock(&nv_rs_rom_lab_lock);
    for (i = 0; i < NV_RS_ROM_LAB_SLOTS; i++) {
        kvfree(nv_rs_rom_lab[i].bytes);
        nv_rs_rom_lab[i].bytes = NULL;
        nv_rs_rom_lab[i].len = 0;
    }
    mutex_unlock(&nv_rs_rom_lab_lock);
}
#endif
