export function implementation({root}) {
  return {
    selectContacts({properties, multiple}, signal) {
      const {contacts} = root.ownerDocument.defaultView.navigator;
      if (!contacts?.select)
        return Promise.reject(Error("This browser has no contact picker. Let the person type the address or number instead."));
      return new Promise((resolve, reject) => {
        // The page cannot close the browser's picker, so a cancelled call only ignores its answer.
        const cancel = () => reject(Error("Cancelled"));
        if (signal?.aborted) return cancel();
        signal?.addEventListener("abort", cancel, {once: true});
        contacts.select(properties, {multiple: multiple === true})
          .then(people => resolve(people.map(({name, email, tel}) => ({name: name ?? [], email: email ?? [], tel: tel ?? []}))), reject)
          .finally(() => signal?.removeEventListener("abort", cancel));
      });
    },
  };
}
