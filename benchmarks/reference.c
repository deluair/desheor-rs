#define _POSIX_C_SOURCE 200809L
#include <math.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <string.h>

enum { DRAWS = 4, ARMS = 2, METRICS = 4, WIDTH = ARMS * METRICS };
typedef struct {
    uint64_t report;
    size_t beds, n;
    double days, price;
} Hospital;
static Hospital *rows;
static size_t sites, volume, *order;
static int largest_first(const void *x, const void *y) {
    size_t a = rows[*(const size_t *)x].n, b = rows[*(const size_t *)y].n;
    return (b > a) - (a > b);
}
static double (*parts)[WIDTH];
static atomic_size_t next;
static volatile uint64_t seed = 42;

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

static inline void sift(double *times, size_t n, size_t i, double end) {
    while (4*i+1 < n) {
        size_t first = 4*i+1, j = first;
        for (size_t k = first+1; k < first+4 && k < n; ++k)
            if (times[k] < times[j]) j = k;
        if (end <= times[j]) break;
        times[i] = times[j];
        i = j;
    }
    times[i] = end;
}
static inline double seize(double *times, size_t n, double at, double stay) {
    double start = fmax(at, times[0]);
    sift(times,n,0,start+stay);
    return start;
}

static void compute(void) {
    for (;;) {
        size_t job = atomic_fetch_add_explicit(&next, 1, memory_order_relaxed);
        if (job >= sites*DRAWS) return;
        job = order[job / DRAWS] + sites * (job % DRAWS);
        Hospital h = rows[job % sites];
        uint64_t root = child(mix(seed),job/sites);
        double scale = 1. + 0.1*(2.*uniform(child(root,0),0)-1.);
        uint64_t key = child(child(root,1),h.report);
        double gap = 365./h.n, los = scale*h.days/h.n, force = 0.03/365.;
        double *a = calloc(h.beds,sizeof(double)), *b = calloc(h.beds+1,sizeof(double));
        if (!a || !b) abort();
        int split = 0, heap = 0;
        size_t cursor = 0;
        double at = 0, totals[WIDTH] = {0};
        enum { BLOCK = 128 };
        double gaps[BLOCK], stays[BLOCK];
        for (size_t first = 0; first < h.n; first += BLOCK) {
            size_t len = h.n-first < BLOCK ? h.n-first : BLOCK;
            for (size_t i = 0; i < len; i++) {
                uint64_t k = child(key,first+i);
                gaps[i] = uniform(k,0);
                stays[i] = uniform(k,1);
            }
            for (size_t i = 0; i < len; i++) {
                at -= gap * log(gaps[i]);
                double stay = -los * log(stays[i]);
                double span = -expm1(-force*stay)/force;
                if (!heap) {
                    for (int p = 0; a[cursor] > at && p < 128; p++)
                        if (++cursor == h.beds) cursor = 0;
                    if (a[cursor] <= at) {
                        a[cursor] = at + stay;
                        double w = span * exp(-force*at);
                        totals[3] += w;
                        totals[7] += w;
                        if (++cursor == h.beds) cursor = 0;
                        continue;
                    }
                    for (size_t j = (h.beds+3)/4; j-- > 0;) sift(a,h.beds,j,a[j]);
                    heap = 1;
                }
                if (!split && a[0] > at) {
                    memcpy(b, a, sizeof(*a)*h.beds);
                    for (size_t j = h.beds; j; j = (j-1)/4) b[j] = b[(j-1)/4];
                    b[0] = 0.;
                    split = 1;
                }
                double x = seize(a,h.beds,at,stay);
                double y = split ? seize(b,h.beds+1,at,stay) : x;
                double w = span * exp(-force*x);
                totals[0] += x - at;
                totals[1] += x > at;
                totals[3] += w;
                totals[4] += y - at;
                totals[5] += y > at;
                totals[7] += x == y ? w : span * exp(-force*y);
            }
        }
        for (int i = 0; i < WIDTH; i += METRICS) totals[i+2] = totals[i+3]*h.price;
        for (int i = 0; i < WIDTH; ++i) parts[job][i] = totals[i];
        free(a);
        free(b);
    }
}

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ready = PTHREAD_COND_INITIALIZER, done = PTHREAD_COND_INITIALIZER;
static int epoch, pending;

static void *worker(void *unused) {
    (void)unused;
    pthread_mutex_lock(&lock);
    for (int pass = 0; pass < 8; ++pass) {
        while (epoch == pass) pthread_cond_wait(&ready,&lock);
        pthread_mutex_unlock(&lock);
        compute();
        pthread_mutex_lock(&lock);
        if (--pending == 0) pthread_cond_signal(&done);
    }
    pthread_mutex_unlock(&lock);
    return NULL;
}

static void run(int threads, double *out) {
    for (size_t i = 0; i < sites; ++i) order[i] = i;
    qsort(order,sites,sizeof(*order),largest_first);
    atomic_store(&next,0);
    pthread_mutex_lock(&lock);
    pending = threads-1;
    ++epoch;
    pthread_cond_broadcast(&ready);
    pthread_mutex_unlock(&lock);
    compute();
    pthread_mutex_lock(&lock);
    while (pending) pthread_cond_wait(&done,&lock);
    pthread_mutex_unlock(&lock);
    for (int d = 0; d < DRAWS; ++d) {
        double sums[WIDTH] = {0};
        for (size_t j = 0; j < sites; ++j)
            for (int k = 0; k < WIDTH; ++k) sums[k] += parts[d*sites+j][k];
        for (int k = 0; k < WIDTH; ++k) *out++ = sums[k]/volume;
    }
}
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC,&t);
    return t.tv_sec + 1e-9*t.tv_nsec;
}
int main(int argc, char **argv) {
    if (argc != 2) return 1;
    int threads = atoi(argv[1]);
    if (threads < 1 || threads > 64 || scanf("%zu",&sites)!=1 || !sites) return 1;
    rows = calloc(sites,sizeof(*rows));
    parts = calloc(sites*DRAWS,sizeof(*parts));
    order = calloc(sites,sizeof(*order));
    if (!rows || !parts || !order) return 1;
    for (size_t i = 0; i < sites; ++i) {
        Hospital *h = &rows[i];
        unsigned long long id;
        double cost, ip, op;
        if (scanf("%llu%zu%zu%lf%lf%lf%lf",&id,&h->beds,&h->n,&h->days,&cost,&ip,&op)!=7
            || !h->beds || !h->n) return 1;
        h->report = id;
        h->price = cost/h->days * (ip/(ip+op));
        volume += h->n;
    }
    pthread_t handles[64];
    for (int i = 1; i < threads; i++)
        if (pthread_create(&handles[i],NULL,worker,NULL)) abort();
    double out[DRAWS*WIDTH];
    run(threads,out);
    for (int i = 0; i < 7; i++) {
        double start = now();
        run(threads,out);
        printf("%.12f [",1000.*(now()-start));
        for (int j = 0; j < DRAWS*WIDTH; j++) printf("%s%.17g",j ? ", " : "",out[j]);
        puts("]");
    }
    for (int i = 1; i < threads; i++)
        if (pthread_join(handles[i],NULL)) abort();
    free(order);
    free(rows);
    free(parts);
}
