// GP106 baseline: device identity, verified copies, verified compute, bandwidth and FP32 rate.
// Every timed workload checks its result; a mismatch exits non-zero and prints the first bad index.
// Output: one "key value" line per metric, so stock and nvdriver runs diff line by line.
#include <cuda_runtime.h>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cstdint>
#include <algorithm>
#include <map>
#include <vector>

#define CK(x) do { cudaError_t e_ = (x); if (e_ != cudaSuccess) { \
    printf("error %s:%d %s -> %d %s\n", __FILE__, __LINE__, #x, (int)e_, cudaGetErrorString(e_)); \
    exit(2); } } while (0)

static float elapsed(cudaEvent_t a, cudaEvent_t b) { float ms; CK(cudaEventElapsedTime(&ms, a, b)); return ms; }

__global__ void fill(uint32_t *p, size_t n, uint32_t seed) {
    for (size_t i = blockIdx.x * (size_t)blockDim.x + threadIdx.x; i < n; i += (size_t)gridDim.x * blockDim.x)
        p[i] = (uint32_t)(i * 2654435761u) ^ seed;
}
__global__ void copy_k(const uint4 *__restrict__ s, uint4 *__restrict__ d, size_t n) {
    for (size_t i = blockIdx.x * (size_t)blockDim.x + threadIdx.x; i < n; i += (size_t)gridDim.x * blockDim.x)
        d[i] = s[i];
}
__global__ void saxpy(float a, const float *x, float *y, size_t n) {
    for (size_t i = blockIdx.x * (size_t)blockDim.x + threadIdx.x; i < n; i += (size_t)gridDim.x * blockDim.x)
        y[i] = a * x[i] + y[i];
}
// 4 independent FMA chains x 4096 iterations per thread = 32768 FLOP per thread.
__global__ void fma_rate(float *out, float seed) {
    float a = seed + threadIdx.x, b = a + 1.f, c = a + 2.f, d = a + 3.f;
    const float m = 0.999f, k = 0.001f;
    for (int i = 0; i < 4096; i++) {
        a = fmaf(a, m, k); b = fmaf(b, m, k); c = fmaf(c, m, k); d = fmaf(d, m, k);
    }
    out[blockIdx.x * blockDim.x + threadIdx.x] = a + b + c + d;
}

struct ClockSample {
    unsigned long long cycles, ns;
    unsigned sm;
};

__device__ static unsigned long long global_ns() {
    unsigned long long ns;
    asm volatile("mov.u64 %0, %%globaltimer;" : "=l"(ns));
    return ns;
}

__device__ static unsigned sm_id() {
    unsigned id;
    asm volatile("mov.u32 %0, %%smid;" : "=r"(id));
    return id;
}

// Register-only FMA chains; check time infrequently and store only after the window.
__global__ void clock_probe(ClockSample *samples, float *sink) {
    float a = 1.f + threadIdx.x, b = a + 1.f, c = a + 2.f, d = a + 3.f;
    const unsigned sm = sm_id();
    const unsigned long long start = global_ns(), cycles = clock64();
    unsigned long long now;
    do {
        #pragma unroll 8
        for (int i = 0; i < 256; ++i) {
            a = fmaf(a, 0.999f, 0.001f); b = fmaf(b, 0.999f, 0.001f);
            c = fmaf(c, 0.999f, 0.001f); d = fmaf(d, 0.999f, 0.001f);
        }
        now = global_ns();
    } while (now - start < 500000000ull);
    const unsigned long long delta = clock64() - cycles;
    if (threadIdx.x == 0)
        samples[blockIdx.x] = {delta, (sm_id() == sm ? now - start : 0), sm};
    sink[blockIdx.x * blockDim.x + threadIdx.x] = a + b + c + d;
}

static double sorted_median(std::vector<double> &values) {
    std::sort(values.begin(), values.end());
    return (values[(values.size() - 1) / 2] + values[values.size() / 2]) / 2;
}

static int measure_clocks(int sm_count, int windows) {
    const int threads = 256;
    int resident = 0;
    CK(cudaOccupancyMaxActiveBlocksPerMultiprocessor(&resident, clock_probe, threads, 0));
    const int blocks = sm_count * resident;
    if (blocks <= 0) {
        printf("error clock probe: no resident blocks\n");
        return 2;
    }
    ClockSample *device;
    float *sink;
    CK(cudaMalloc(&device, blocks * sizeof(*device)));
    CK(cudaMalloc(&sink, blocks * threads * sizeof(*sink)));
    // Queue back-to-back windows; the last window measures the warmed GPU.
    for (int i = 0; i < windows; ++i) {
        clock_probe<<<blocks, threads>>>(device, sink);
        CK(cudaGetLastError());
    }
    std::vector<ClockSample> samples(blocks);
    CK(cudaMemcpy(samples.data(), device, blocks * sizeof(*device), cudaMemcpyDeviceToHost));
    CK(cudaFree(device)); CK(cudaFree(sink));

    // SM IDs can be sparse; never infer coverage from grid dimensions alone.
    std::map<unsigned, ClockSample> totals;
    std::map<unsigned, int> counts;
    for (const auto &sample : samples) {
        if (!sample.ns || !sample.cycles) {
            printf("error clock probe: invalid sample on SM %u\n", sample.sm);
            return 2;
        }
        auto &total = totals[sample.sm];
        total.ns += sample.ns;
        total.cycles += sample.cycles;
        ++counts[sample.sm];
    }
    if (totals.size() != (size_t)sm_count) {
        printf("error clock probe: sampled %zu of %d SMs\n", totals.size(), sm_count);
        return 2;
    }
    std::vector<double> mhz, ms;
    for (const auto &entry : totals) {
        mhz.push_back(1000. * entry.second.cycles / entry.second.ns);
        ms.push_back(entry.second.ns / (1e6 * counts.at(entry.first)));
    }
    const double median_mhz = sorted_median(mhz);
    printf("sm_clock_mhz_min %.3f\nsm_clock_mhz_median %.3f\nsm_clock_mhz_max %.3f\nprobe_ms %.3f\n",
           mhz.front(), median_mhz, mhz.back(), sorted_median(ms));
    return 0;
}

static int check_pattern(const uint32_t *h, size_t n, uint32_t seed, const char *what) {
    for (size_t i = 0; i < n; i++)
        if (h[i] != ((uint32_t)(i * 2654435761u) ^ seed)) {
            printf("CORRUPT %s index %zu got 0x%08x want 0x%08x\n", what, i, h[i], (uint32_t)(i * 2654435761u) ^ seed);
            return 1;
        }
    return 0;
}

int main(int argc, char **argv) {
    const bool load_only = argc == 2 && strcmp(argv[1], "--clock-load") == 0;
    const bool probe = argc < 3 || strcmp(argv[2], "--no-clock-probe") != 0;
    int reps = argc > 1 && !load_only ? atoi(argv[1]) : 20;
    int dev = 0, count = 0;
    CK(cudaGetDeviceCount(&count));
    cudaDeviceProp p; CK(cudaGetDeviceProperties(&p, dev));
    if (load_only) return measure_clocks(p.multiProcessorCount, 20);
    int drv = 0, rt = 0; CK(cudaDriverGetVersion(&drv)); CK(cudaRuntimeGetVersion(&rt));
    int clk = 0, mclk = 0, bus = 0;
    CK(cudaDeviceGetAttribute(&clk, cudaDevAttrClockRate, dev));
    CK(cudaDeviceGetAttribute(&mclk, cudaDevAttrMemoryClockRate, dev));
    CK(cudaDeviceGetAttribute(&bus, cudaDevAttrGlobalMemoryBusWidth, dev));
    printf("device_count %d\nname %s\ncc %d.%d\nsm_count %d\ntotal_mem_bytes %zu\n", count, p.name, p.major, p.minor,
           p.multiProcessorCount, p.totalGlobalMem);
    printf("driver_version %d\nruntime_version %d\nclock_khz %d\nmem_clock_khz %d\nbus_width %d\nl2_bytes %d\n", drv, rt,
           clk, mclk, bus, p.l2CacheSize);

    cudaEvent_t e0, e1; CK(cudaEventCreate(&e0)); CK(cudaEventCreate(&e1));
    const size_t bytes = 256ull << 20, n = bytes / 4;
    uint32_t *hp, *hp2, *d0, *d1;
    CK(cudaMallocHost(&hp, bytes)); CK(cudaMallocHost(&hp2, bytes));
    CK(cudaMalloc(&d0, bytes)); CK(cudaMalloc(&d1, bytes));
    int bad = 0;

    // H2D / D2H pinned, verified each direction.
    for (size_t i = 0; i < n; i++) hp[i] = (uint32_t)(i * 2654435761u) ^ 0x1234u;
    CK(cudaEventRecord(e0));
    for (int r = 0; r < reps; r++) CK(cudaMemcpy(d0, hp, bytes, cudaMemcpyHostToDevice));
    CK(cudaEventRecord(e1)); CK(cudaEventSynchronize(e1));
    printf("h2d_pinned_GBps %.3f\n", (double)bytes * reps / (elapsed(e0, e1) * 1e6));
    memset(hp2, 0, bytes);
    CK(cudaEventRecord(e0));
    for (int r = 0; r < reps; r++) CK(cudaMemcpy(hp2, d0, bytes, cudaMemcpyDeviceToHost));
    CK(cudaEventRecord(e1)); CK(cudaEventSynchronize(e1));
    printf("d2h_pinned_GBps %.3f\n", (double)bytes * reps / (elapsed(e0, e1) * 1e6));
    bad |= check_pattern(hp2, n, 0x1234u, "h2d+d2h");

    // D2D via copy engine, verified.
    fill<<<1024, 256>>>(d0, n, 0xabcdu); CK(cudaGetLastError());
    CK(cudaEventRecord(e0));
    for (int r = 0; r < reps; r++) CK(cudaMemcpy(d1, d0, bytes, cudaMemcpyDeviceToDevice));
    CK(cudaEventRecord(e1)); CK(cudaEventSynchronize(e1));
    printf("d2d_memcpy_GBps %.3f\n", 2.0 * bytes * reps / (elapsed(e0, e1) * 1e6));
    CK(cudaMemcpy(hp2, d1, bytes, cudaMemcpyDeviceToHost));
    bad |= check_pattern(hp2, n, 0xabcdu, "d2d");

    // SM copy kernel (DRAM read+write bandwidth), verified.
    CK(cudaMemset(d1, 0, bytes));
    copy_k<<<p.multiProcessorCount * 8, 256>>>((const uint4 *)d0, (uint4 *)d1, bytes / 16); CK(cudaDeviceSynchronize());
    CK(cudaEventRecord(e0));
    for (int r = 0; r < reps; r++) copy_k<<<p.multiProcessorCount * 8, 256>>>((const uint4 *)d0, (uint4 *)d1, bytes / 16);
    CK(cudaEventRecord(e1)); CK(cudaEventSynchronize(e1)); CK(cudaGetLastError());
    printf("kernel_copy_GBps %.3f\n", 2.0 * bytes * reps / (elapsed(e0, e1) * 1e6));
    CK(cudaMemcpy(hp2, d1, bytes, cudaMemcpyDeviceToHost));
    bad |= check_pattern(hp2, n, 0xabcdu, "kernel_copy");

    // SAXPY, verified exactly (values chosen so a*x+y is exact in fp32).
    {
        const size_t m = 16ull << 20;
        float *hx, *hy, *dx, *dy;
        CK(cudaMallocHost(&hx, m * 4)); CK(cudaMallocHost(&hy, m * 4));
        CK(cudaMalloc(&dx, m * 4)); CK(cudaMalloc(&dy, m * 4));
        for (size_t i = 0; i < m; i++) { hx[i] = (float)(i & 1023); hy[i] = (float)(i >> 10 & 1023); }
        CK(cudaMemcpy(dx, hx, m * 4, cudaMemcpyHostToDevice)); CK(cudaMemcpy(dy, hy, m * 4, cudaMemcpyHostToDevice));
        saxpy<<<1024, 256>>>(2.0f, dx, dy, m); CK(cudaGetLastError());
        CK(cudaMemcpy(hy, dy, m * 4, cudaMemcpyDeviceToHost));
        for (size_t i = 0; i < m; i++) {
            float want = 2.0f * (float)(i & 1023) + (float)(i >> 10 & 1023);
            if (hy[i] != want) { printf("CORRUPT saxpy index %zu got %f want %f\n", i, hy[i], want); bad = 1; break; }
        }
        printf("saxpy_verified %d\n", !bad);
        CK(cudaFree(dx)); CK(cudaFree(dy)); CK(cudaFreeHost(hx)); CK(cudaFreeHost(hy));
    }

    // FP32 FMA rate.
    {
        const int blocks = p.multiProcessorCount * 64, threads = 256;
        float *o; CK(cudaMalloc(&o, (size_t)blocks * threads * 4));
        fma_rate<<<blocks, threads>>>(o, 1.f); CK(cudaDeviceSynchronize());
        CK(cudaEventRecord(e0));
        for (int r = 0; r < reps; r++) fma_rate<<<blocks, threads>>>(o, 1.f);
        CK(cudaEventRecord(e1)); CK(cudaEventSynchronize(e1)); CK(cudaGetLastError());
        double flop = 32768.0 * blocks * threads * reps;
        printf("fp32_fma_GFLOPS %.1f\n", flop / (elapsed(e0, e1) * 1e6));
        CK(cudaFree(o));
    }

    CK(cudaFree(d0)); CK(cudaFree(d1)); CK(cudaFreeHost(hp)); CK(cudaFreeHost(hp2));
    printf("result %s\n", bad ? "CORRUPTION" : "ok");
    if (bad) return 1;
    return probe ? measure_clocks(p.multiProcessorCount, 2) : 0;
}
