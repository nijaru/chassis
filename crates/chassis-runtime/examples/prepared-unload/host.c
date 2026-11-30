/* Native qualification host, not a CLAP host or a framework API. */
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

struct control_call {
    int (*probe)(void);
    int result;
};

static void *run_control(void *arg) {
    struct control_call *call = arg;
    call->result = call->probe();
    return NULL;
}

static void fail(const char *message) {
    fprintf(stderr, "prepared-unload: %s\n", message ? message : "unknown loader error");
    fflush(stderr);
    /* A failed probe did not establish the fence. Do not unload it. */
    _Exit(EXIT_FAILURE);
}

static int is_loaded(const char *path) {
    void *reference = dlopen(path, RTLD_NOLOAD | RTLD_NOW | RTLD_LOCAL);
    if (!reference) {
        return 0;
    }
    if (dlclose(reference) != 0) {
        fail(dlerror());
    }
    return 1;
}

int main(int argc, char **argv) {
    int allow_resident = argc == 3 && strcmp(argv[2], "--allow-resident") == 0;
    if (argc != 2 && !allow_resident) {
        fail("expected an absolute dylib path [--allow-resident]");
    }
    alarm(45); /* Bound a stuck native join as well as the Rust handshakes. */
    const char *path = argv[1];
    for (int cycle = 1; cycle <= 2; ++cycle) {
        void *handle = dlopen(path, RTLD_NOW | RTLD_LOCAL);
        if (!handle) {
            fail(dlerror());
        }
        if (!is_loaded(path)) {
            fail("RTLD_NOLOAD could not observe the loaded probe");
        }

        dlerror();
        /* POSIX dlsym permits conversion to the symbol's function pointer type. */
        struct control_call call = {
            .probe = (int (*)(void))dlsym(handle, "chassis_prepared_unload_probe"),
            .result = -1,
        };
        const char *error = dlerror();
        if (error || !call.probe) {
            fail(error ? error : "null probe symbol");
        }
        /* This host-owned thread must exit too, including any Rust TLS cleanup,
         * before the loader reference can go away. The host main never enters Rust. */
        pthread_t control;
        if (pthread_create(&control, NULL, run_control, &call) != 0 ||
            pthread_join(control, NULL) != 0) {
            fail("control thread did not join");
        }
        if (call.result != 0) {
            fail("worker/result shutdown fence did not complete");
        }
        if (dlclose(handle) != 0) {
            fail(dlerror());
        }
        if (is_loaded(path)) {
            if (!allow_resident) {
                fail("dlclose succeeded but the image is still loaded");
            }
            puts("prepared-unload: joined and reclaimed; loader retained the closed image");
            return EXIT_SUCCESS;
        }
        printf("prepared-unload: cycle %d joined and reclaimed before unload\n", cycle);
    }
    return EXIT_SUCCESS;
}
