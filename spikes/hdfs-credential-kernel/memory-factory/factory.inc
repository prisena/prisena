/* Controlled native-only factory. Generic named resolve below is unchanged. */
krb5_error_code KRB5_CALLCONV
prisena_kt_memory_create_exclusive(krb5_context context,
                                  const struct prisena_kt_memory_id *private_id,
                                  krb5_keytab *out)
{
    static const char prefix[] = "prisena-hdfs-empty-";
    static const char hex[] = "0123456789abcdef";
    char name[sizeof(prefix) + PRISENA_KT_MEMORY_ID_BYTES * 2];
    const size_t prefix_len = sizeof(prefix) - 1;
    const size_t name_len = sizeof(name) - 1;
    krb5_mkt_list_node *node, *created = NULL;
    krb5_error_code err = 0;
    size_t i, inspected = 0;

    _Static_assert(sizeof("MEMORY:") - 1 + sizeof(name) <=
                   PRISENA_KT_MEMORY_FACTORY_NAME_LIMIT,
                   "controlled MEMORY name must fit its fixed bound");
    if (out == NULL)
        return EINVAL;
    *out = NULL;
    if (context == NULL || private_id == NULL)
        return EINVAL;

    memcpy(name, prefix, prefix_len);
    for (i = 0; i < PRISENA_KT_MEMORY_ID_BYTES; i++) {
        name[prefix_len + i * 2] = hex[private_id->bytes[i] >> 4];
        name[prefix_len + i * 2 + 1] = hex[private_id->bytes[i] & 15];
    }
    name[name_len] = '\0';

    KTGLOCK;
    for (node = krb5int_mkt_list;
         node != NULL && inspected < PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT;
         node = node->next) {
        inspected++;
        if (strnlen(KTNAME(node->keytab), sizeof(name)) == name_len &&
            memcmp(KTNAME(node->keytab), name, name_len) == 0) {
            err = EEXIST;
            goto done;
        }
    }
    if (inspected == PRISENA_KT_MEMORY_FACTORY_TABLE_LIMIT) {
        err = E2BIG;
        goto done;
    }
    err = create_list_node(name, &created);
    if (err)
        goto done;
    KTREFCNT(created->keytab) = 1;
    created->next = krb5int_mkt_list;
    krb5int_mkt_list = created;
    *out = created->keytab;
done:
    KTGUNLOCK;
    return err;
}
