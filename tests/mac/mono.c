// Stands in for the Mono runtime of Hearthstone: the few structures the overlay reads, at the
// places where Unity 2022.3 has them on a Mac. See `crates/bo-mem/src/mono.rs`.

#include <stdint.h>
#include <string.h>

typedef unsigned char Block[0x600];
static Block domain, assembly, image, classes, fields, info, vtable, statics, state, list, items;
static void *table[1], *assemblies[2];

static void put(void *block, int offset, const void *pointer) {
    memcpy((char *)block + offset, &pointer, 8);
}
static void number(void *block, int offset, uint32_t value) {
    memcpy((char *)block + offset, &value, 4);
}

// Set at the start like in the real one. Otherwise the compiler leaves the variable out.
static void *root;
__attribute__((visibility("default"), noinline)) void *mono_get_root_domain(void) { return root; }

__attribute__((constructor)) static void start(void) {
    root = domain;
    put(domain, 0xB0, assemblies);
    assemblies[0] = assembly;
    put(assembly, 0x10, "Assembly-CSharp");
    put(assembly, 0x60, image);
    number(image, 0x4D0 + 0x18, 1);
    put(image, 0x4D0 + 0x20, table);
    table[0] = classes;
    put(classes, 0x40, "GameState");
    put(classes, 0x48, "");
    number(classes, 0x54, 3);
    put(classes, 0x90, fields);
    put(classes, 0xC8, info);
    number(classes, 0xF8, 2);
    put(fields, 0x08, "s_instance");
    number(fields, 0x18, 0x10);
    put(fields, 0x28, "m_availableRacesInBattlegroundsExcludingAmalgam");
    number(fields, 0x38, 0x120);
    put(info, 8, vtable);
    put(vtable, 0x48 + 3 * 8, statics);
    put(statics, 0x10, state);
    put(state, 0x120, list);
    put(list, 0x10, items);
    number(list, 0x18, 5);
    put(items, 0x18, (void *)8);
    const int32_t races[5] = {15, 24, 18, 20, 14};
    memcpy(items + 0x20, races, sizeof races);
}
