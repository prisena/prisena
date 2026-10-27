/**
 * Licensed to the Apache Software Foundation (ASF) under one
 * or more contributor license agreements.  See the NOTICE file
 * distributed with this work for additional information
 * regarding copyright ownership.  The ASF licenses this file
 * to you under the Apache License, Version 2.0 (the
 * "License"); you may not use this file except in compliance
 * with the License.  You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package org.apache.hadoop.hdfs.net;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.channels.ServerSocketChannel;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.apache.hadoop.classification.InterfaceAudience;
import org.apache.hadoop.hdfs.DFSUtilClient;
import org.apache.hadoop.hdfs.server.datanode.SecureDataNodeStarter.SecureResources;
import org.apache.hadoop.ipc.Server;

@InterfaceAudience.Private
public class TcpPeerServer implements PeerServer {
  static final Logger LOG = LoggerFactory.getLogger(TcpPeerServer.class);

  private final ServerSocket serverSocket;
  private volatile Socket unresolvedAcceptedSocket;

  /**
   * Create a non-secure TcpPeerServer.
   *
   * @param socketWriteTimeout    The Socket write timeout in ms.
   * @param bindAddr              The address to bind to.
   * @param backlogLength         The length of the tcp accept backlog
   * @throws IOException
   */
  public TcpPeerServer(int socketWriteTimeout,
                       InetSocketAddress bindAddr,
                       int backlogLength) throws IOException {
    this.serverSocket = (socketWriteTimeout > 0) ?
          ServerSocketChannel.open().socket() : new ServerSocket();
    Server.bind(serverSocket, bindAddr, backlogLength);
  }

  private TcpPeerServer(ServerSocket unbound) {
    this.serverSocket = unbound;
  }

  /** The development group retains the returned unbound owner before bind can fail. */
  public static TcpPeerServer createUnboundForPrisena(int socketWriteTimeout) throws IOException {
    if (socketWriteTimeout <= 0) throw new IOException("NIO TCP write-timeout support required");
    return new TcpPeerServer(ServerSocketChannel.open().socket());
  }

  public void bindForPrisena(InetSocketAddress address, int backlog) throws IOException {
    if (serverSocket.isBound() || serverSocket.isClosed()) throw new IOException("fresh TCP bind owner required");
    Server.bind(serverSocket, address, backlog);
  }

  public void setAcceptTimeoutForPrisena(int millis) throws IOException {
    if (millis < 1 || millis > 1000) throw new IOException("bounded TCP accept timeout required");
    serverSocket.setSoTimeout(millis);
  }

  /**
   * Create a secure TcpPeerServer.
   *
   * @param secureResources   Security resources.
   */
  public TcpPeerServer(SecureResources secureResources) {
    this.serverSocket = secureResources.getStreamingSocket();
  }
  
  /**
   * @return     the IP address which this TcpPeerServer is listening on.
   */
  public InetSocketAddress getStreamingAddr() {
    return new InetSocketAddress(
        serverSocket.getInetAddress().getHostAddress(),
        serverSocket.getLocalPort());
  }

  @Override
  public void setReceiveBufferSize(int size) throws IOException {
    this.serverSocket.setReceiveBufferSize(size);
  }

  @Override
  public int getReceiveBufferSize() throws IOException {
    return this.serverSocket.getReceiveBufferSize();
  }

  @Override
  public Peer accept() throws IOException, SocketTimeoutException {
    if (unresolvedAcceptedSocket != null) throw new IOException("accepted socket close remains uncertain");
    Socket accepted = serverSocket.accept();
    try {
      return DFSUtilClient.peerFromSocket(accepted);
    } catch (IOException | RuntimeException | Error failure) {
      // DFSUtilClient already attempts close in its failure finally. Its helper
      // does not return that close outcome. Never retry and overwrite uncertainty.
      unresolvedAcceptedSocket = accepted;
      throw failure;
    }
  }

  /** Persistent observation only; never retries an uncertain accepted-Socket close. */
  public boolean hasUnresolvedConversionCloseForPrisena() {
    return unresolvedAcceptedSocket != null;
  }

  @Override
  public String getListeningString() {
    return serverSocket.getLocalSocketAddress().toString();
  }
  
  @Override
  public void close() throws IOException {
    serverSocket.close();
    if (unresolvedAcceptedSocket != null) throw new IOException("accepted socket close remains uncertain");
  }

  @Override
  public String toString() {
    return "TcpPeerServer(" + getListeningString() + ")";
  }
}
