import { useCallback, useEffect, useRef, useState } from "react";

export function useLocalPanelStatus<T>({
  fetcher,
  formatError,
  enabled = true,
}: {
  fetcher: () => Promise<T>;
  formatError: (reason: unknown) => string;
  enabled?: boolean;
}) {
  const [data, setData] = useState<T | null>(null);
  const [loading, setLoading] = useState(enabled);
  const [error, setError] = useState("");
  const mountedRef = useRef(true);
  const requestIdRef = useRef(0);
  const inFlightRef = useRef<Promise<T | null> | null>(null);
  const fetcherRef = useRef(fetcher);
  fetcherRef.current = fetcher;
  const formatErrorRef = useRef(formatError);
  formatErrorRef.current = formatError;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const load = useCallback(async (): Promise<T | null> => {
    const requestId = ++requestIdRef.current;
    if (mountedRef.current) {
      setLoading(true);
    }
    const task = (async (): Promise<T | null> => {
      try {
        const next = await fetcherRef.current();
        if (!mountedRef.current || requestId !== requestIdRef.current) return next;
        setData(next);
        setError("");
        setLoading(false);
        return next;
      } catch (reason) {
        if (mountedRef.current && requestId === requestIdRef.current) {
          setError(formatErrorRef.current(reason));
          setLoading(false);
        }
        return null;
      } finally {
        if (requestId === requestIdRef.current) {
          inFlightRef.current = null;
        }
      }
    })();
    inFlightRef.current = task;
    return task;
  }, []);

  const retry = useCallback(async (): Promise<T | null> => {
    if (inFlightRef.current) return inFlightRef.current;
    return load();
  }, [load]);

  return {
    data,
    setData,
    loading,
    error,
    setError,
    load,
    retry,
  };
}
