export const APP_NAME = 'VOD2Clips';

export function appTitle(version?: string): string {
  return version ? `${APP_NAME} ${version}` : APP_NAME;
}
