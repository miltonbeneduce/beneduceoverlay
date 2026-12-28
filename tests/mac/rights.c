#include <Security/Security.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
static double now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW) / 1e9; }
int main(int count, char **a) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (count > 2) {
        AuthorizationItem item = {"system.privilege.taskport", 0, NULL, 0};
        AuthorizationRights rights = {1, &item};
        AuthorizationRef ref = NULL;
        double start = now();
        printf("flags %s: ", a[2]);
        OSStatus status = AuthorizationCreate(&rights, NULL, atoi(a[2]), &ref);
        printf("%d in %.2f\n", (int)status, now() - start);
    }
    if (count > 3) return 0;
    mach_port_t task = 0;
    double start = now();
    printf("task_for_pid: ");
    kern_return_t result = task_for_pid(mach_task_self(), atoi(a[1]), &task);
    printf("%d port %d in %.2f\n", result, task, now() - start);
}
