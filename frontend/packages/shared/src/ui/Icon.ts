import { h } from 'vue';
import type { FunctionalComponent } from 'vue';
import type { IconName } from './icons';

export interface IconProps {
  name: IconName;
  size?: number;
}

export const Icon: FunctionalComponent<IconProps> = ({ name, size }) =>
  h('i', {
    class: ['icon', `icon-${name}`],
    style: size ? { fontSize: `${size}px` } : undefined,
    'aria-hidden': 'true',
  });

Icon.props = ['name', 'size'];
