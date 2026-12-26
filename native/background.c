// Scheduling hints apply only to the thread doing library maintenance.
#if defined(__linux__)
#define _GNU_SOURCE
#include <limits.h>
#include <sched.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

static int capacity(int cpu, const char *attribute) {
    char path[128];
    snprintf(path, sizeof(path), "/sys/devices/system/cpu/cpu%d/%s", cpu, attribute);
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    int value;
    int ok = fscanf(f, "%d", &value);
    fclose(f);
    return ok == 1 ? value : 0;
}

static void prefer_small_cores(void) {
    cpu_set_t allowed, small;
    if (sched_getaffinity(0, sizeof(allowed), &allowed)) return;
    int low = INT_MAX, high = 0;
    CPU_ZERO(&small);
    for (int i = 0; i < CPU_SETSIZE; ++i) {
        if (!CPU_ISSET(i, &allowed)) continue;
        int value = capacity(i, "cpu_capacity");
        if (!value) value = capacity(i, "cpufreq/cpuinfo_max_freq");
        if (!value) return;
        if (value > high) high = value;
        if (value < low) {
            CPU_ZERO(&small);
            low = value;
        }
        if (value == low) CPU_SET(i, &small);
    }
    // Ignore small differences in per-core turbo frequencies.
    if (low < high * 0.9) sched_setaffinity(0, sizeof(small), &small);
}

void performous_background_thread(void) {
    struct sched_param param = {0};
    setpriority(PRIO_PROCESS, 0, 19);
    sched_setscheduler(0, SCHED_IDLE, &param);
#ifdef SYS_ioprio_set
    syscall(SYS_ioprio_set, 1, 0, 3 << 13); // IOPRIO_WHO_PROCESS, IOPRIO_CLASS_IDLE
#endif
    prefer_small_cores();
}
#elif defined(_WIN32)
// MinGW hides SetThreadInformation when targeting older Windows versions.
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0602
#endif
#include <windows.h>
void performous_background_thread(void) {
    HANDLE thread = GetCurrentThread();
    if (!SetThreadPriority(thread, THREAD_MODE_BACKGROUND_BEGIN))
        SetThreadPriority(thread, THREAD_PRIORITY_LOWEST);
#if defined(THREAD_POWER_THROTTLING_EXECUTION_SPEED) && _WIN32_WINNT >= 0x0602
    THREAD_POWER_THROTTLING_STATE eco = {
        THREAD_POWER_THROTTLING_CURRENT_VERSION,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED
    };
    SetThreadInformation(thread, ThreadPowerThrottling, &eco, sizeof(eco));
#endif
}
#elif defined(__APPLE__)
#include <pthread/qos.h>
void performous_background_thread(void) {
    pthread_set_qos_class_self_np(QOS_CLASS_BACKGROUND, 0);
}
#else
void performous_background_thread(void) {}
#endif
