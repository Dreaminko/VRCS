export function createLazyModuleLoader<T>(importer: () => Promise<T>): () => Promise<T> {
  let pending: Promise<T> | undefined;
  return () => {
    pending ??= importer().catch((error) => {
      pending = undefined;
      throw error;
    });
    return pending;
  };
}
