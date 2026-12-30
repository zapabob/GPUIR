#include "task.cuh"
#include <cstdio>
#include <cstdlib>
#include <vector>
using namespace gpuir;

static void check(cudaError_t e) {
    if (e!=cudaSuccess) {
        fprintf(stderr,"%s\n",cudaGetErrorString(e));
        std::exit(2);
    }
}
struct Row { Input input; unsigned cancel; unsigned trace[4][2]; };
static_assert(sizeof(Row)==44);
int main(int argc,char** argv) {
    if (argc!=2) return 1;
    constexpr unsigned n=65539, blocks=(n+127)/128;
    std::vector<Row> rows(n);
    FILE* f=nullptr;
    if (fopen_s(&f,argv[1],"rb") || fread(rows.data(),sizeof(Row),n,f)!=n || fgetc(f)!=EOF) return 1;
    fclose(f);
    cudaDeviceProp dev{};
    check(cudaGetDeviceProperties(&dev,0));
    std::vector<Input> inputs(n);
    std::vector<Task> tasks(n);
    std::vector<unsigned char> mask(n);
    for(unsigned i=0;i<n;i++) inputs[i]=rows[i].input;
    Task* states=nullptr;
    Input* data=nullptr;
    unsigned char* cancel=nullptr;
    check(cudaMalloc(&states,n*sizeof(Task)));
    check(cudaMalloc(&data,n*sizeof(Input)));
    check(cudaMalloc(&cancel,n));
    check(cudaMemcpy(data,inputs.data(),n*sizeof(Input),cudaMemcpyHostToDevice));
    start<<<blocks,128>>>(states,data,n);
    check(cudaGetLastError());
    for(unsigned round=0;round<4;round++) {
        for(unsigned i=0;i<n;i++) mask[i]=rows[i].cancel==round;
        check(cudaMemcpy(cancel,mask.data(),n,cudaMemcpyHostToDevice));
        step<<<blocks,128>>>(states,cancel,n);
        check(cudaGetLastError());
        check(cudaMemcpy(tasks.data(),states,n*sizeof(Task),cudaMemcpyDeviceToHost));
        for(unsigned i=0;i<n;i++){
            const auto& t=tasks[i];
            const unsigned* expected=rows[i].trace[round];
            if (t.status!=expected[0] || t.value!=expected[1]){
                fprintf(stderr,"round %u task %u got (%u,%u) expected (%u,%u)\n",
                        round,i,t.status,t.value,expected[0],expected[1]);
                return 3;
            }
        }
    }
    check(cudaFree(cancel)); check(cudaFree(data)); check(cudaFree(states));
    printf("%s sm_%d%d matched %u tasks across four launches\n",dev.name,dev.major,dev.minor,n);
}
