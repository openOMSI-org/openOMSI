// One versions request per launcher session; each Home visit can subscribe while it is pending.
export function createReleaseCache(fetchVersions) {
  let pending;
  let list = null;
  return {
    read: () => list,
    subscribe(setList) {
      pending ||= Promise.resolve().then(fetchVersions).catch(() => ({ list: [] })).then((data) => {
        list = data?.list || [];
        return list;
      });
      let gone = false;
      pending.then((value) => {
        if (!gone) setList(value);
      });
      return () => { gone = true; };
    },
  };
}
