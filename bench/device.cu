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
struct Row { Input input; unsigned cancel,notify; unsigned trace[4][5][5]; };
static_assert(sizeof(Row)==416);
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
    std::vector<unsigned char> mask(n), wake(n);
    for(unsigned i=0;i<n;i++) inputs[i]=rows[i].input;
    Task* states=nullptr;
    Input* data=nullptr;
    unsigned char *cancel=nullptr,*notify=nullptr;
    check(cudaMalloc(&states,n*sizeof(Task)));
    check(cudaMalloc(&data,n*sizeof(Input)));
    check(cudaMalloc(&cancel,n));
    check(cudaMemcpy(data,inputs.data(),n*sizeof(Input),cudaMemcpyHostToDevice));
    check(cudaMalloc(&notify,n));
    for(unsigned mode=0;mode<4;mode++){
        start<<<blocks,128>>>(states,data,n);
        check(cudaGetLastError());
        for(unsigned round=0;round<5;round++) {
            for(unsigned i=0;i<n;i++) mask[i]=rows[i].cancel==round;
            check(cudaMemcpy(cancel,mask.data(),n,cudaMemcpyHostToDevice));
            if(!mode) step<<<blocks,128>>>(states,cancel,n);
            else {
                for(unsigned i=0;i<n;i++) wake[i]=rows[i].notify==round;
                check(cudaMemcpy(notify,wake.data(),n,cudaMemcpyHostToDevice));
                const unsigned budget=mode==1 ? 1 : mode==3 && round==0 ? 0 : 4;
                drive<<<blocks,128>>>(states,cancel,notify,n,budget);
            }
            check(cudaGetLastError());
            check(cudaMemcpy(tasks.data(),states,n*sizeof(Task),cudaMemcpyDeviceToHost));
            for(unsigned i=0;i<n;i++){
                const auto& t=tasks[i];
                const unsigned* expected=rows[i].trace[mode][round];
                const unsigned got[]={t.status,t.value,t.wakes,t.polls,t.scheduled};
                for(unsigned k=0;k<5;k++) if(got[k]!=expected[k]){
                    fprintf(stderr,"mode %u round %u task %u field %u got %u expected %u\n",
                            mode,round,i,k,got[k],expected[k]);
                    return 3;
                }
            }
        }
    }
    check(cudaFree(notify));
    check(cudaFree(cancel)); check(cudaFree(data)); check(cudaFree(states));
    printf("%s sm_%d%d matched %u tasks across four scheduling modes and five rounds\n",dev.name,dev.major,dev.minor,n);
}
