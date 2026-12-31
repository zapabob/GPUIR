// Each block owns one function. The high bit marks the start of a MIR
// block in a destination word and distinguishes MIR targets from the next
// comparison within a switch. Legacy streams carry instruction indices.
#include <cub/block/block_scan.cuh>
constexpr unsigned block_threads=128;
__global__ void prepare_wide(const Plan* plans,unsigned* words,unsigned* invalid) {
    const Plan p=plans[blockIdx.x];
    if (p.kind!=8) return;
    const unsigned lane=threadIdx.x;
    unsigned* stream=words+p.op;
    const bool marked=(p.c&mir_blocks)!=0;
    const unsigned abi=p.c&~mir_blocks;
    constexpr unsigned items=instruction_limit/block_threads;
    static_assert(items*block_threads==instruction_limit);
    using Scan=cub::BlockScan<unsigned,block_threads>;
    __shared__ typename Scan::TempStorage scratch;
    __shared__ unsigned starts[instruction_limit],checks;
    __shared__ uint8_t heads[instruction_limit];
    if (!lane) checks=0;
    unsigned marks[items],ranks[items],count;
    const unsigned first=lane*items;
    for (unsigned k=0;k<items;k++) {
        const unsigned m=first+k<p.a ? stream[12*(first+k)+1]>>31 : 0;
        marks[k]=m;
        heads[first+k]=static_cast<uint8_t>(m);
    }
    Scan(scratch).ExclusiveSum(marks,ranks,count);
    for (unsigned k=0;k<items;k++)
        if (marks[k]) starts[ranks[k]]=first+k;
    __syncthreads();
    bool bad=marked ? (!abi || !count || starts[0]!=0) : count!=0;
    unsigned sites=0;
    if (abi==2 && lane<p.b && stream[12*p.a+lane]>8) bad=true;
    for (unsigned j=lane;j<p.a;j+=block_threads) {
        auto s=stream+12*j;
        const unsigned op=s[0],dst=s[1]&~mir_blocks;
        s[1]=dst;
        const bool control=op>=26 && op<=28;
        if (!op || op==16 || op>45 || (dst&255)>=64 || (dst>>8)>8) bad=true;
        if ((control || op==15 || op>=29) && dst>=64) bad=true;
        if (!abi && (op>=26 || (j+1==p.a && dst!=0))) bad=true;
        if (abi && j+1==p.a && !control) bad=true;
        if ((control || op>=41) && s[3]!=255) bad=true;
        if ((op==26 && s[2]!=255) || (op==27 && s[2]>=64) || (op==28 && s[2]!=0)) bad=true;
        for (unsigned k=2;k<4;k++) if (s[k]!=255 && s[k]>=64) bad=true;
        if (op==15) {
            ++sites;
            if (dst!=s[2] || s[3]!=255 || j+1==p.a ||
                (s[8]!=26 && s[8]!=27 && (s[8]<40 || s[8]>45))) bad=true;
        }
        if (op==26 || op==27) {
            for (unsigned k=4;k<=(op==26?4u:5u);k++) {
                const unsigned target=s[k];
                if (marked && (target&mir_blocks)) {
                    const unsigned block=target&~mir_blocks;
                    if (block>=count) bad=true;
                    else s[k]=starts[block];
                } else if (target>=p.a || (marked && (k!=5 || target!=j+1 ||
                    heads[target] || stream[12*target]!=27))) bad=true;
            }
        }
    }
    if (sites) atomicAdd(&checks,sites);
    __syncthreads();
    if (!lane && checks>site_limit) bad=true;
    // Legacy straight-line plans have an implicit return and no CFG.
    if (!lane && !abi) {
        Live defined=p.b==1?2:6;
        for (unsigned j=0;j<p.a;j++) {
            const auto s=stream+12*j;
            for (unsigned k=2;k<4;k++)
                if (s[k]!=255 && !(defined&local_bit(s[k]))) bad=true;
            defined|=local_bit(s[1]&255);
        }
    }
    if (__syncthreads_or(bad) && !lane) atomicOr(invalid,1u);
}
