#include <stdlib.h>

void * __cdecl msvc_op_new(unsigned int sz) {
    return malloc(sz ? sz : 1);
}

void __cdecl msvc_op_delete(void *p) {
    free(p);
}

typedef void (__attribute__((thiscall)) *ctor_fn)(void *);
typedef void (__attribute__((thiscall)) *dtor_fn)(void *);

void __stdcall msvc_eh_vec_dtor(void *ptr, unsigned int size, int count, dtor_fn pDtor) {
    char *p = (char *)ptr + size * (unsigned int)count;
    while (--count >= 0) {
        p -= size;
        pDtor(p);
    }
}

void __stdcall msvc_eh_vec_ctor(void *ptr, unsigned int size, int count, ctor_fn pCtor, dtor_fn pDtor) {
    (void)pDtor;
    char *p = (char *)ptr;
    for (int i = 0; i < count; ++i) {
        pCtor(p);
        p += size;
    }
}
