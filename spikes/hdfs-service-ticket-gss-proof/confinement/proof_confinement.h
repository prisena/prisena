#ifndef PRISENA_GSS_PROOF_CONFINEMENT_H
#define PRISENA_GSS_PROOF_CONFINEMENT_H
#include <stddef.h>
int proof_validate_empty_environment(char *error,size_t capacity);
int proof_enter_sandbox(const char *worker_scope,const char *mit_prefix,
    const char *bridge_dir,char *error,size_t capacity);
int proof_render_profile(const char *worker_scope,const char *mit_prefix,
    const char *bridge_dir,char *output,size_t capacity);
#endif
