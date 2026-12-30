import AsyncStorage from '@react-native-async-storage/async-storage';
import { OFFICIAL_SERVER, savedIssuer } from './servers';

/** What the app remembers between launches. Nothing secret: the sign-in is in the Keychain (auth.ts). */
export type Settings = {
  /** The Quple server: the one address people choose. */
  serverUrl: string;
  /** Where that server says to sign in, as of when it was chosen. */
  identityUrl: string;
};

const KEY = 'quple.settings';

export async function loadSettings(): Promise<Settings> {
  let saved: Partial<Settings> = {};
  try {
    saved = JSON.parse((await AsyncStorage.getItem(KEY)) ?? '{}');
  } catch {}
  const serverUrl = saved.serverUrl || OFFICIAL_SERVER;
  return { serverUrl, identityUrl: savedIssuer(serverUrl, saved.identityUrl) };
}

export async function saveSettings(settings: Settings): Promise<void> {
  await AsyncStorage.setItem(KEY, JSON.stringify(settings));
}
