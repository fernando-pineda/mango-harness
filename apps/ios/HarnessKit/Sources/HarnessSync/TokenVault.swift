import Foundation
import Security

public struct KeychainError: Error {
    public let status: OSStatus
}

public struct TokenVault: Sendable {
    private let service: String

    public init(service: String) {
        self.service = service
    }

    private var query: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "daemon"]
    }

    public func load() throws -> Endpoint? {
        var item: CFTypeRef?
        let search = query.merging([kSecReturnData: true]) { $1 }
        switch SecItemCopyMatching(search as CFDictionary, &item) {
        case errSecSuccess:
            guard let data = item as? Data else { throw KeychainError(status: errSecDecode) }
            return try JSONDecoder().decode(Endpoint.self, from: data)
        case errSecItemNotFound: return nil
        case let status: throw KeychainError(status: status)
        }
    }

    public func save(_ endpoint: Endpoint) throws {
        try clear()
        let item = query.merging([
            kSecValueData: try JSONEncoder().encode(endpoint),
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 }
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }

    public func clear() throws {
        let status = SecItemDelete(query as CFDictionary)
        guard [errSecSuccess, errSecItemNotFound].contains(status) else {
            throw KeychainError(status: status)
        }
    }
}
