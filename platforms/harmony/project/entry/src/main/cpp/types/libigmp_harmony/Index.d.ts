import { resourceManager } from '@kit.LocalizationKit';

interface Player {
  setup(directory: string, resources: resourceManager.ResourceManager, chinese: boolean, wake: () => void): number;
  surface(id: string): number;
  render(width: number, height: number, scale: number): number;
  touch(kind: number, x: number, y: number): number;
  insets(left: number, top: number, right: number, bottom: number): number;
  command(code: number): number;
  events(): string;
  delay(): number;
}
declare const player: Player;
export default player;
