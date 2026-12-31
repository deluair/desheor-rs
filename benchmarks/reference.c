#define _POSIX_C_SOURCE 200809L
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>
enum { N = 32768, D = 16 };
static uint64_t mix(uint64_t x) {
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    return x ^ (x >> 31);
}
static uint64_t child(uint64_t k, uint64_t i) {
    return mix(k + i * 0x9e3779b97f4a7c15ULL + 0xd1b54a32d192ed03ULL);
}
static double uniform(uint64_t k, int i) {
    return ((child(k,i) >> 12) + 0.5) / 4503599627370496.;
}
static void run(uint64_t seed, long long out[4]) {
    double totals[4] = {0};
    for (int d=0; d<D; d++) {
        uint64_t draw = child(mix(seed),d);
        double scale = 0.8 + 0.4 * uniform(child(draw,0),0);
        for (int a=0; a<2; a++) {
            double cost=0, qaly=0;
            for (int b=0; b<N; b+=1024) {
                double bc=0, bq=0;
                for (int p=b; p<b+1024; p++) {
                    uint64_t k = child(child(draw,1),p);
                    double t=0, c=0, q=0;
                    for (int j=0; j<3 && t<10; j++) {
                        uint64_t line = child(k,j);
                        double prog = j==2 ? INFINITY : -log(uniform(line,0))/((0.6+0.1*j)*(1-0.2*a));
                        double death = -log(uniform(line,1))/(scale*(0.12+0.15*j));
                        double dt = fmin(fmin(prog,death),10-t);
                        double w = exp(-0.03*t)*(-expm1(-0.03*dt)/0.03);
                        c += (12000+3000*j+1500*a)*w;
                        q += (0.85-0.12*j)*w;
                        if (death<prog || dt>=10-t) break;
                        t += dt;
                    }
                    bc+=c; bq+=q;
                }
                cost+=bc; qaly+=bq;
            }
            totals[2*a]+=cost/N; totals[2*a+1]+=qaly/N;
        }
    }
    for(int i=0;i<4;i++) out[i]=llround(totals[i]*(i%2 ? 1e9 : 1e5));
}
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC,&t);
    return t.tv_sec + 1e-9*t.tv_nsec;
}
int main(void) {
    volatile uint64_t seed=42;
    long long out[4], check[4];
    run(seed,check);
    for (int i=0; i<9; i++) {
        double start=now();
        run(seed,out);
        double elapsed=now()-start;
        for (int j=0;j<4;j++) if (check[j]!=out[j]) return 1;
        printf("%.12f [%lld, %lld, %lld, %lld]\n",elapsed,out[0],out[1],out[2],out[3]);
    }
}
