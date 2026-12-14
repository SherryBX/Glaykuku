import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { BarShell, canStartBarDrag } from '../bar/BarShell';
import { SearchInput } from '../bar/SearchInput';

describe('BarShell geometry, slots, and transparent outer-margin click handling', () => {
  it('hides with reason blur when clicking outside the bar surface', () => {
    const onHideBar = vi.fn();
    render(
      <BarShell onHideBar={onHideBar}>
        <SearchInput />
      </BarShell>,
    );

    fireEvent.pointerDown(screen.getByTestId('gk-stage'));
    expect(onHideBar).toHaveBeenCalledTimes(1);
    expect(onHideBar).toHaveBeenCalledWith('blur');
  });

  it('does not hide when clicking inside the bar or an open flyout', () => {
    const onHideBar = vi.fn();
    render(
      <BarShell onHideBar={onHideBar} flyout={<button type="button">Action</button>}>
        <SearchInput />
      </BarShell>,
    );

    fireEvent.pointerDown(screen.getByTestId('gk-bar'));
    fireEvent.pointerDown(screen.getByRole('combobox'));
    fireEvent.pointerDown(screen.getByRole('button', { name: 'Action' }));

    expect(onHideBar).not.toHaveBeenCalled();
  });

  it('renders optional chip slot and keeps idle bar single-row with no flyout by default', () => {
    const { rerender } = render(
      <BarShell>
        <SearchInput />
      </BarShell>,
    );

    expect(screen.queryByTestId('gk-chip-slot')).not.toBeInTheDocument();
    expect(screen.queryByTestId('gk-flyout-slot')).not.toBeInTheDocument();

    rerender(
      <BarShell chip={<span>Visual Studio Code</span>}>
        <SearchInput />
      </BarShell>,
    );
    const chipSlot = screen.getByTestId('gk-chip-slot');
    expect(chipSlot).toHaveAttribute('data-slot', 'chip');
    expect(chipSlot).toHaveTextContent('Visual Studio Code');
  });

  it('classifies bar chrome, empty input, filled input, and buttons for native dragging', () => {
    render(
      <BarShell rightSlot={<button type="button">Avatar</button>}>
        <SearchInput />
      </BarShell>,
    );

    const bar = screen.getByTestId('gk-bar');
    const input = screen.getByRole('combobox');
    const avatarBtn = screen.getByRole('button', { name: 'Avatar' });

    expect(canStartBarDrag(bar)).toBe('immediate');
    expect(canStartBarDrag(input)).toBe('threshold');
    expect(canStartBarDrag(avatarBtn)).toBe('none');

    fireEvent.change(input, { target: { value: 'vscode' } });
    expect(canStartBarDrag(input)).toBe('none');
  });
});
