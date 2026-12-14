import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { Avatar, extractAvatarInitial } from '../bar/Avatar';

describe('Avatar (34px borderless circular profile control)', () => {
  it('extracts CJK first char, uppercased English initial, or G fallback', () => {
    expect(extractAvatarInitial('张三')).toBe('张');
    expect(extractAvatarInitial('sherry')).toBe('S');
    expect(extractAvatarInitial('  ')).toBe('G');
    expect(extractAvatarInitial(undefined)).toBe('G');
  });

  it('renders 2x srcSet image with zero border/shadow/outline and falls back on image error', () => {
    const onOpenMenu = vi.fn();
    render(
      <Avatar
        src="/avatar-1x.png"
        src2x="/avatar-2x.png"
        displayName="Sherry"
        onOpenMenu={onOpenMenu}
      />,
    );

    const button = screen.getByTestId('gk-avatar');
    const img = screen.getByTestId('gk-avatar-img');
    expect(img).toHaveAttribute('src', '/avatar-1x.png');
    expect(img).toHaveAttribute('srcset', '/avatar-1x.png 1x, /avatar-2x.png 2x');

    const btnStyle = window.getComputedStyle(button);
    expect(btnStyle.boxShadow === '' || btnStyle.boxShadow === 'none').toBe(true);
    expect(btnStyle.borderWidth === '' || btnStyle.borderWidth === '0px').toBe(true);

    // Click and right-click both open the profile menu
    fireEvent.click(button);
    fireEvent.contextMenu(button);
    expect(onOpenMenu).toHaveBeenCalledTimes(2);

    // Image load error gracefully switches to initial gradient fallback
    fireEvent.error(img);
    expect(screen.queryByTestId('gk-avatar-img')).not.toBeInTheDocument();
    expect(screen.getByTestId('gk-avatar-fallback')).toHaveTextContent('S');
  });
});
