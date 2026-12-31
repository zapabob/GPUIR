// The instruction graph is private to one CUDA thread. Slots 0..4 are fixed
// by the calling convention and all remaining virtual locals may share storage.
using Live = unsigned long long;
// A local reference uses bits 0..5 for its pointer and bit 6 for a qword.
// The top two bits distinguish it from argument fields and immediates.
__host__ __device__ bool local_ref(unsigned slot) {
    return (slot>>30)==1;
}
__device__ Live local_bit(unsigned slot) {
    return slot<64 ? (1ULL<<slot) : 0;
}
__device__ bool branch(unsigned op) {
    return op==20 || op==21 || (op>=25 && op<=27);
}
__device__ bool assigns(unsigned op) {
    if (op>=54 && op<=62) return true;
    return op!=0 && !branch(op) && op!=22 && op!=24 && op!=28 && op!=29 && op!=31 && op!=39 && (op<41 || op==47 || op==51 || op==52);
}
__device__ bool allocate_slots(Plan plan,unsigned* stream,unsigned* labels,Live* in,bool& spilled) {
    Live conflict[64]={}, active=0;
    for(unsigned i=0;i<plan.a;i++) {
        in[i]=0;
        auto s=stream+8*i;
        if ((s[0]&255)==0) labels[s[1]]=i;
    }
    // Iterate to a fixed point, including loop-carried values and switch edges.
    bool changed=true;
    for (unsigned pass=0;pass<=plan.a && changed;pass++) {
        changed=false;
        for (unsigned i=plan.a;i--!=0;) {
            auto s=stream+8*i;
            unsigned op=s[0]&255;
            Live out=(i+1==plan.a || op==20 || op==22 || op==46 || op==49 || op==50 ||
                      (op>=25 && op<=28))?0:in[i+1];
            if (branch(op)) out|=in[labels[s[1]]];
            Live def=assigns(op)?local_bit(s[1]):0;
            // A store through a pointer uses the pointer, never defines it.
            Live use=local_bit(s[2])|local_bit(s[3]);
            for (unsigned j=1;j<=3;j++)
                if (local_ref(s[j])) use|=local_bit(s[j]&63);
            Live next=(out&~def)|use;
            if (next!=in[i]) {changed=true;in[i]=next;}
            active|=def|use;
            if (def) conflict[s[1]]|=out&~def;
        }
    }
    if (changed) return false;
    unsigned physical[64]={};
    for (unsigned v=0;v<5;v++) physical[v]=v;
    for (unsigned v=5;v<64;v++) {
        if (!(active&local_bit(v))) continue;
        Live taken=0;
        for (unsigned j=5;j<v;j++) {
            if ((conflict[v]&local_bit(j)) || (conflict[j]&local_bit(v)))
                taken|=local_bit(physical[j]);
        }
        unsigned r=5;
        while(r<64 && (taken&local_bit(r))) ++r;
        if (r==64) return false;
        spilled|=r>=12;
        physical[v]=r;
    }
    for (unsigned i=0;i<plan.a;i++) {
        auto s=stream+i*8;
        if (assigns(s[0]&255) && s[1]<64) s[1]=physical[s[1]];
        for (unsigned j=2;j<=3;j++) if (s[j]<64) s[j]=physical[s[j]];
        for (unsigned j=1;j<=3;j++)
            if (local_ref(s[j])) s[j]=(s[j]&~63u)|physical[s[j]&63];
    }
    return true;
}
