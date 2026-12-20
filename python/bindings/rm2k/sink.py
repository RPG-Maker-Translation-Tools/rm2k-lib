"""Binary writers accepted by dump and the low-level codecs."""
from .diag import BufferFull, WriteError


def write_all(stream, data):
    pos = 0
    while pos < len(data):
        count = stream.write(data if not pos else memoryview(data)[pos:])
        if not isinstance(count, int) or not 0 < count <= len(data) - pos:
            raise WriteError("write() did not return a valid byte count")
        pos += count


class CountSink:
    def __init__(self):
        self.count = 0

    def write(self, data):
        self.count += len(data)
        return len(data)

    def __len__(self):
        return self.count


class SliceSink:
    def __init__(self, buffer):
        self.buffer = memoryview(buffer).cast("B")
        if self.buffer.readonly:
            raise TypeError("expected writable buffer")
        self.pos = 0

    def write(self, data):
        end = self.pos + len(data)
        if end > len(self.buffer):
            raise BufferFull("output buffer full")
        self.buffer[self.pos:end] = data
        self.pos = end
        return len(data)

    def __len__(self):
        return self.pos

    @property
    def data(self):
        return self.buffer[:self.pos]
