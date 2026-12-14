import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { BarShell } from '../bar/BarShell';
import { SearchInput } from '../bar/SearchInput';

describe('BarShell transparent outer-margin click handling', () => {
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
});
