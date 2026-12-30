#include <cuda_runtime.h>
#include <cstdio>
#include "wrap.cuh"
namespace checked {
#include "check.cuh"
}
namespace choice {
#include "choose.cuh"
}
namespace guard {
#include "guard.cuh"
}
extern "C" unsigned formula(unsigned, unsigned);

struct Sample {
    unsigned wrap, value;
    bool ok;
    unsigned branch, guarded;
    bool branch_ok, guarded_ok;
};

__global__ void run(Sample *out) {
    const unsigned i = blockIdx.x * blockDim.x + threadIdx.x;
    const unsigned a = i % 2 ? 0xffffffffu - i : i;
    const unsigned b = i % 3 ? i : 0xffffffffu - i;
    Sample s = {};
    s.guarded = 42;
    s.branch_ok = choice::gpuir(a, b, &s.branch);
    s.guarded_ok = guard::gpuir(a, b, &s.guarded);
    if (gpuir(a, b, &s.wrap)) {
        s.ok = checked::gpuir(a, b, &s.value);
    }
    out[i] = s;
}

static bool success(cudaError_t status) {
    if (status == cudaSuccess) return true;
    std::fprintf(stderr, "%s\n", cudaGetErrorString(status));
    return false;
}

int main() {
    constexpr unsigned count = 4096;
    Sample host[count], *device = nullptr;
    if (!success(cudaMalloc(&device, sizeof host))) return 1;
    run<<<count / 128, 128>>>(device);
    const bool copied = success(cudaGetLastError()) &&
        success(cudaMemcpy(host, device, sizeof host, cudaMemcpyDeviceToHost));
    if (!success(cudaFree(device)) || !copied) return 2;
    for (unsigned i = 0; i < count; ++i) {
        const unsigned a = i % 2 ? 0xffffffffu - i : i;
        const unsigned b = i % 3 ? i : 0xffffffffu - i;
        const unsigned expected = formula(a, b);
        const bool valid = a + 3ULL * b <= 0xffffffffULL;
        const unsigned branch = a < b ? b - a : a + 3u * b;
        const bool guarded = a < b || valid;
        if (!host[i].branch_ok || host[i].branch != branch ||
            host[i].guarded_ok != guarded || host[i].guarded != (guarded ? branch : 42u) ||
            host[i].wrap != expected || host[i].ok != valid ||
            host[i].value != (valid ? expected : 0u)) {
            std::fprintf(stderr, "Mismatch at %u\n", i);
            return 3;
        }
    }
    std::puts("4096 CUDA samples passed");
}
