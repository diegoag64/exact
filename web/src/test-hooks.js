// `entry` is the app's record of the send or read that makes the call, or says how to ask whether
// the read still waits.
function $testCall(name, args, run, entry) {
  const hook = globalThis.__exactSourceCall, send = entry?.mutation;
  return hook ? hook(name, structuredClone(args), run, {
    target: send === undefined ? '' : hostTargets[1][mutations[send].base ?? send],
    live: entry?.live ?? (() => entry?.status !== 'Cancelled'),
    imported: !!entry?.imported,
  }) : run();
}
const $testOperations = {/*operations*/};
function $testOperation(module, operation, args, run, entry) {
  const name = $testOperations[module + ' ' + operation];
  return name ? $testCall(name, args, run, entry) : run();
}
{
  const values = {/*values*/};
  const has = name => Object.hasOwn(values, name);
  const persisted = typeof PERSIST_SLOTS === 'undefined' ? [] : PERSIST_SLOTS;
  globalThis.__exactTest = {
    has,
    // Stage the language and the browser facts for the opening turn, whose guards and
    // actions read them.
    async prepare(keys) {
      for (const key of keys) {
        if (!persisted.some(row => row[1] === key && 'saved' in row))
          throw Error('The page did not restore the stored setting ' + key);
      }
      this.staging = true;
      try {
        if (typeof $textsSelect === 'function') await $textsSelect();
        if (typeof platformFirst === 'function') platformFirst();
      } finally { this.staging = false; }
    },
    read: name => has(name) ? structuredClone(values[name]()) : undefined,
    persistKeys: Object.fromEntries(persisted.map(([i, key]) => [hostSlots[i], key])),
    // The rows after the declared resources are individual members of keyed resources.
    pending: () => hostTargets[0].filter((_, i) => resources[i].pending || resources[i].pendingMore).length,
  };
}
