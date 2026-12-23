import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { DiscoveredLanServer, LanPairClaimResult } from "../../integrations/types";
import {
  mapLanPinClaimError,
  mapLanPinRequestError,
  sanitizeLanPinDigits,
  type LanPinRequestState,
} from "./lan-pairing-helpers";

export interface LanPairingApi {
  discoverLanServers: typeof integrationsApi.discoverLanServers;
  requestLanServerPairPin: typeof integrationsApi.requestLanServerPairPin;
  pairLanServerWithPin: typeof integrationsApi.pairLanServerWithPin;
}

export interface LanPairCompletionOutcome {
  notice?: string;
  reset?: boolean;
}

export type LanPairCompletionCallback = (
  result: LanPairClaimResult,
  isCurrent: () => boolean,
) => Promise<LanPairCompletionOutcome | void> | LanPairCompletionOutcome | void;

export interface UseLanServerPairingOptions {
  api?: LanPairingApi;
}

export function useLanServerPairing(options?: UseLanServerPairingOptions) {
  const { t } = useTranslation();
  const [discoveredLan, setDiscoveredLan] = useState<DiscoveredLanServer[]>([]);
  const [scanningLan, setScanningLan] = useState(false);
  const [scanLanDone, setScanLanDone] = useState(false);
  const [scanLanError, setScanLanError] = useState("");
  const [pinInput, setPinInputState] = useState("");
  const [pinBusy, setPinBusyState] = useState(false);
  const [pinRequestState, setPinRequestState] = useState<LanPinRequestState>("idle");
  const [pinError, setPinError] = useState("");
  const [pinPairedNotice, setPinPairedNotice] = useState("");

  const mountedRef = useRef(true);
  const scanRequestIdRef = useRef(0);
  const pinRequestIdRef = useRef(0);
  const pinPairRequestIdRef = useRef(0);
  const pinInputRef = useRef(pinInput);
  const pinBusyRef = useRef(pinBusy);
  const tRef = useRef(t);
  tRef.current = t;
  const apiRef = useRef<LanPairingApi>(options?.api ?? integrationsApi);
  apiRef.current = options?.api ?? integrationsApi;

  const setPinInput = useCallback((value: string) => {
    const digits = sanitizeLanPinDigits(value);
    pinInputRef.current = digits;
    setPinInputState(digits);
  }, []);

  const setPinBusy = useCallback((busy: boolean) => {
    pinBusyRef.current = busy;
    setPinBusyState(busy);
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      scanRequestIdRef.current += 1;
      pinRequestIdRef.current += 1;
      pinPairRequestIdRef.current += 1;
    };
  }, []);

  const cancelPinPairing = useCallback(() => {
    pinRequestIdRef.current += 1;
    pinPairRequestIdRef.current += 1;
    setPinBusy(false);
    setPinInput("");
    setPinRequestState("idle");
    setPinError("");
    setPinPairedNotice("");
  }, [setPinBusy, setPinInput]);

  const resetPairingState = useCallback(() => {
    scanRequestIdRef.current += 1;
    pinRequestIdRef.current += 1;
    pinPairRequestIdRef.current += 1;
    setDiscoveredLan([]);
    setScanningLan(false);
    setScanLanDone(false);
    setScanLanError("");
    setPinBusy(false);
    setPinInput("");
    setPinRequestState("idle");
    setPinError("");
    setPinPairedNotice("");
  }, [setPinBusy, setPinInput]);

  const scanLanServers = useCallback(async () => {
    const requestId = ++scanRequestIdRef.current;
    setScanningLan(true);
    setScanLanDone(false);
    setScanLanError("");
    try {
      const servers = await apiRef.current.discoverLanServers();
      if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
      setDiscoveredLan(servers);
      setScanLanDone(true);
    } catch {
      if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
      setDiscoveredLan([]);
      setScanLanDone(false);
      setScanLanError(tRef.current("settings.apiManagement.lanScanFailed"));
    } finally {
      if (mountedRef.current && scanRequestIdRef.current === requestId) {
        setScanningLan(false);
      }
    }
  }, []);

  const requestServerPin = useCallback(async (server: DiscoveredLanServer) => {
    const requestId = ++pinRequestIdRef.current;
    setPinRequestState("requesting");
    setPinError("");
    setPinPairedNotice("");
    try {
      await apiRef.current.requestLanServerPairPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
      });
      if (mountedRef.current && pinRequestIdRef.current === requestId) {
        setPinRequestState("sent");
      }
    } catch (err) {
      if (!mountedRef.current || pinRequestIdRef.current !== requestId) return;
      const mapped = mapLanPinRequestError(err, tRef.current);
      if (mapped.unsupported) {
        setPinRequestState("unsupported");
        return;
      }
      setPinRequestState("idle");
      setPinError(mapped.message);
    }
  }, []);

  const pairWithPin = useCallback(async (
    server: DiscoveredLanServer,
    onPaired?: LanPairCompletionCallback,
  ): Promise<LanPairClaimResult | null> => {
    const digits = sanitizeLanPinDigits(pinInputRef.current);
    if (digits.length !== 6 || pinBusyRef.current) return null;
    const requestId = ++pinPairRequestIdRef.current;
    const isCurrent = () => mountedRef.current && pinPairRequestIdRef.current === requestId;
    setPinBusy(true);
    setPinError("");
    setPinPairedNotice("");
    try {
      const result = await apiRef.current.pairLanServerWithPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
        pin: digits,
      });
      if (!isCurrent()) return null;
      if (onPaired) {
        const outcome = await onPaired(result, isCurrent);
        if (!isCurrent()) return null;
        if (outcome?.reset) {
          pinRequestIdRef.current += 1;
          setPinInput("");
          setPinRequestState("idle");
          setPinError("");
          setPinPairedNotice("");
        } else if (outcome?.notice !== undefined) {
          setPinInput("");
          setPinPairedNotice(outcome.notice);
        }
      }
      return result;
    } catch (err) {
      if (!isCurrent()) return null;
      setPinError(mapLanPinClaimError(err, tRef.current));
      return null;
    } finally {
      if (isCurrent()) {
        setPinBusy(false);
      }
    }
  }, [setPinBusy, setPinInput]);

  const updatePinInput = useCallback((value: string) => {
    setPinInput(value);
    setPinError("");
    setPinPairedNotice("");
  }, [setPinInput]);

  return {
    discoveredLan,
    scanningLan,
    scanLanDone,
    scanLanError,
    pinInput,
    pinDigits: sanitizeLanPinDigits(pinInput),
    pinBusy,
    pinRequestState,
    pinError,
    pinPairedNotice,
    setPinInput,
    updatePinInput,
    scanLanServers,
    requestServerPin,
    pairWithPin,
    cancelPinPairing,
    resetPairingState,
  };
}
